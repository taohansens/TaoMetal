use crate::{apic, smp, tsc};
use core::arch::{asm, global_asm};
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

static PATCH_BARRIER: AtomicBool = AtomicBool::new(false);
static QUIESCENT_ACK: AtomicUsize = AtomicUsize::new(0);
static IS_PATCHED_V2: AtomicBool = AtomicBool::new(false);

extern "C" {
    /// Função alvo no `.text` do Kernel (16 bytes reservados para patch in-place).
    fn live_kernel_service_stub(x: u64) -> u64;
}

global_asm!(
    r#"
    .section .text
    .align 16
    .global live_kernel_service_stub
    live_kernel_service_stub:
        // V1 original: retorna x + 10 (preenchido com NOPs até 16 bytes para caber movabs+jmp!)
        lea rax, [rdi + 10]
        ret
        nop
        nop
        nop
        nop
        nop
        nop
        nop
        nop
        nop
        nop
        nop
        nop
    "#
);

#[no_mangle]
extern "C" fn live_kernel_service_v1(x: u64) -> u64 {
    x.wrapping_add(10)
}

#[no_mangle]
extern "C" fn live_kernel_service_v2(x: u64) -> u64 {
    x.wrapping_mul(3).wrapping_add(1000)
}

/// Chamado pelos núcleos secundários (APs) no loop ocioso: congela em barreira segura durante o patch.
pub fn check_quiescent_barrier() {
    if PATCH_BARRIER.load(Ordering::Acquire) {
        QUIESCENT_ACK.fetch_add(1, Ordering::AcqRel);
        while PATCH_BARRIER.load(Ordering::Acquire) {
            core::hint::spin_loop();
        }
        // Serializa pipeline de instruções após o BSP liberar a barreira
        let _ = core::arch::x86_64::__cpuid(0);
    }
}

pub struct HotPatchResult {
    pub before_val: u64,
    pub after_val: u64,
    pub target_v2: bool,
    pub stub_addr: u64,
    pub target_addr: u64,
    pub paused_aps: usize,
    pub downtime_ns: u64,
}

/// Pausa todos os núcleos secundários via IPI Quiescent Barrier, reescreve o código de máquina
/// de `live_kernel_service_stub` em `.text` (`movabs rax, target; jmp rax`) e retoma sem reboot!
pub fn apply_live_hotpatch() -> HotPatchResult {
    let before_val = unsafe { live_kernel_service_stub(42) };
    let next_v2 = !IS_PATCHED_V2.load(Ordering::Relaxed);
    let target_addr = if next_v2 {
        live_kernel_service_v2 as *const () as u64
    } else {
        live_kernel_service_v1 as *const () as u64
    };
    let stub_addr = live_kernel_service_stub as *const () as u64;

    let expected_aps = smp::active_cpus().saturating_sub(1);
    QUIESCENT_ACK.store(0, Ordering::Release);

    let t0 = tsc::read_tsc();

    // 1. Levanta a barreira e acorda todos os APs via IPI (vetor 0x22)
    PATCH_BARRIER.store(true, Ordering::Release);
    if expected_aps > 0 {
        unsafe { apic::wake_all_aps(); }
        while QUIESCENT_ACK.load(Ordering::Acquire) < expected_aps {
            core::hint::spin_loop();
        }
    }

    // 2. Com todos os outros núcleos congelados, desabilita CR0.WP (bit 16) e grava `movabs rax, imm64; jmp rax`
    unsafe {
        let mut cr0: u64;
        asm!("mov {}, cr0", out(reg) cr0, options(nomem, nostack));
        asm!("mov cr0, {}", in(reg) (cr0 & !(1 << 16)), options(nomem, nostack));

        let dst = stub_addr as *mut u8;
        // 48 B8 <8-byte addr> = movabs rax, target_addr
        core::ptr::write_volatile(dst, 0x48);
        core::ptr::write_volatile(dst.add(1), 0xB8);
        let bytes = target_addr.to_le_bytes();
        for (i, &b) in bytes.iter().enumerate() {
            core::ptr::write_volatile(dst.add(2 + i), b);
        }
        // FF E0 = jmp rax
        core::ptr::write_volatile(dst.add(10), 0xFF);
        core::ptr::write_volatile(dst.add(11), 0xE0);

        // Restaura CR0 e serializa o pipeline de instruções (flush do I-cache/prefetch)
        asm!("mov cr0, {}", in(reg) cr0, options(nomem, nostack));
        let _ = core::arch::x86_64::__cpuid(0);
    }

    // 3. Libera os núcleos secundários!
    PATCH_BARRIER.store(false, Ordering::Release);
    let downtime_ns = tsc::cycles_to_ns(tsc::read_tsc().saturating_sub(t0));

    IS_PATCHED_V2.store(next_v2, Ordering::Release);
    let after_val = unsafe { live_kernel_service_stub(42) };

    HotPatchResult {
        before_val,
        after_val,
        target_v2: next_v2,
        stub_addr,
        target_addr,
        paused_aps: expected_aps,
        downtime_ns,
    }
}
