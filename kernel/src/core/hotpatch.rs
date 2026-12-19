#![allow(dead_code)]

use crate::arch::apic; 
use crate::arch::smp; 
use core::arch::asm;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

static PATCH_BARRIER: AtomicBool = AtomicBool::new(false);
static QUIESCENT_ACK: AtomicUsize = AtomicUsize::new(0);

/// Chamado pelos núcleos secundários (APs) no loop ocioso: congela em barreira segura durante um hot-patch.
pub fn check_quiescent_barrier() {
    if PATCH_BARRIER.load(Ordering::Acquire) {
        QUIESCENT_ACK.fetch_add(1, Ordering::AcqRel);
        while PATCH_BARRIER.load(Ordering::Acquire) {
            core::hint::spin_loop();
        }
        let _ = core::arch::x86_64::__cpuid(0);
    }
}

/// Aplica um patch atômico in-place (`movabs rax, target_addr; jmp rax`) sobre uma função de kernel,
/// pausando todos os núcleos secundários via IPI Quiescent Barrier antes da escrita em `.text`.
pub unsafe fn patch_function(stub_addr: u64, target_addr: u64) {
    let expected_aps = smp::active_cpus().saturating_sub(1);
    QUIESCENT_ACK.store(0, Ordering::Release);

    PATCH_BARRIER.store(true, Ordering::Release);
    if expected_aps > 0 {
        apic::wake_all_aps();
        while QUIESCENT_ACK.load(Ordering::Acquire) < expected_aps {
            core::hint::spin_loop();
        }
    }

    let mut cr0: u64;
    asm!("mov {}, cr0", out(reg) cr0, options(nomem, nostack));
    asm!("mov cr0, {}", in(reg) (cr0 & !(1 << 16)), options(nomem, nostack));

    let dst = stub_addr as *mut u8;
    core::ptr::write_volatile(dst, 0x48);
    core::ptr::write_volatile(dst.add(1), 0xB8);
    for (i, &b) in target_addr.to_le_bytes().iter().enumerate() {
        core::ptr::write_volatile(dst.add(2 + i), b);
    }
    core::ptr::write_volatile(dst.add(10), 0xFF);
    core::ptr::write_volatile(dst.add(11), 0xE0);

    asm!("mov cr0, {}", in(reg) cr0, options(nomem, nostack));
    let _ = core::arch::x86_64::__cpuid(0);

    PATCH_BARRIER.store(false, Ordering::Release);
}
