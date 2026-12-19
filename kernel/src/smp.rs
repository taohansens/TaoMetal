use crate::acpi::AcpiInfo;
use crate::mem;
use core::arch::{asm, global_asm};
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const TRAMPOLINE_ADDR: usize = 0x8000;
const TRAMPOLINE_DATA_CR3: usize = 0x8200;
const TRAMPOLINE_DATA_ENTRY: usize = 0x8208;
const TRAMPOLINE_DATA_STACK: usize = 0x8210;
const TRAMPOLINE_DATA_APIC_ID: usize = 0x8218;
const TRAMPOLINE_GDTR: usize = 0x8220;
const TRAMPOLINE_GDT: usize = 0x8230;

static AP_ACK: AtomicBool = AtomicBool::new(false);
static ACTIVE_CPUS: AtomicUsize = AtomicUsize::new(1); // BSP já está ativo (= 1)
static mut AP_STACK_TOPS: [u64; 16] = [0; 16];

pub fn get_ap_stack_top(apic_id: usize) -> u64 {
    if apic_id < 16 {
        unsafe { (*core::ptr::addr_of!(AP_STACK_TOPS))[apic_id] }
    } else {
        0
    }
}

extern "C" {
    fn ap_trampoline_start();
    fn ap_trampoline_end();
}

// Trampoline real 16-bits -> 32-bits -> 64-bits copiado para 0x8000.
// Todo núcleo secundário (AP) acorda em 16-bits Real Mode no endereço SIPI (0x8000)!
global_asm!(
    r#"
    .code16
    .global ap_trampoline_start
    ap_trampoline_start:
        cli
        cld
        xor ax, ax
        mov ds, ax
        mov es, ax
        mov ss, ax

        // Carrega GDT temporária de 0x8220
        lgdt [0x8220]

        // Ativa Protected Mode (CR0.PE = 1)
        mov eax, cr0
        or eax, 1
        mov cr0, eax

        // Far jump para 32-bits (seletor 0x08)
        .byte 0x66, 0xEA
        .long (0x8000 + (ap_pm32 - ap_trampoline_start))
        .word 0x08

    .code32
    ap_pm32:
        mov ax, 0x18
        mov ds, ax
        mov es, ax
        mov ss, ax

        // Habilita PAE + SSE (OSFXSR | OSXMMEXCPT)
        mov eax, cr4
        or eax, 0x620
        mov cr4, eax

        // Carrega CR3 (Page Tables 64-bits) do BSP
        mov eax, [0x8200]
        mov cr3, eax

        // Habilita Long Mode (IA32_EFER.LME = bit 8) + No-Execute (IA32_EFER.NXE = bit 11)
        mov ecx, 0xC0000080
        rdmsr
        or eax, 0x900
        wrmsr

        // Ativa Paging (CR0.PG = 1) -> Long Mode Ativo!
        mov eax, cr0
        or eax, 0x80000001
        mov cr0, eax

        // Far jump para 64-bits (seletor 0x10)
        .byte 0xEA
        .long (0x8000 + (ap_lm64 - ap_trampoline_start))
        .word 0x10

    .code64
    ap_lm64:
        mov rsp, [0x8210]
        mov rdi, [0x8218]
        mov rax, [0x8208]
        call rax
    1:
        hlt
        jmp 1b
    .global ap_trampoline_end
    ap_trampoline_end:
    "#
);

#[no_mangle]
pub extern "C" fn ap_main(apic_id: u64) -> ! {
    // Troca da GDT temporária do Trampoline para a GDT 64-bits do Kernel (CS = 0x08)!
    crate::gdt::init_ap();
    // Configura PAT Write-Combining, LAPIC, Timer Tickless e IDT neste núcleo
    unsafe {
        crate::paging::setup_pat_wc();
        crate::apic::enable_local_apic();
        crate::apic::init_tickless_timer();
    }
    crate::idt::init();

    let count = ACTIVE_CPUS.fetch_add(1, Ordering::SeqCst) + 1;
    serial_println!("[TaoOS SMP] Nucleo APIC_ID={} acordou em 64-bits! (Total ativos: {})", apic_id, count);

    AP_ACK.store(true, Ordering::Release);

    // Habilita interrupções (Timer Tickless + Wake IPI) e processa fila paralela / SQPOLL sob demanda
    unsafe { asm!("sti"); }
    ap_idle_loop(apic_id as usize);
}

/// Ponto de entrada de recuperação após Auto-Cura por NMI (retorna o núcleo limpo para o pool!)
#[no_mangle]
pub extern "C" fn ap_recovery_entry() -> ! {
    let apic_id = crate::apic::current_apic_id();
    crate::watchdog::mark_healed();
    ap_idle_loop(apic_id);
}

fn ap_idle_loop(apic_id: usize) -> ! {
    loop {
        crate::hotpatch::check_quiescent_barrier();
        crate::cfd::poll(apic_id);
        crate::workqueue::worker_poll(apic_id);
        crate::uring::sqpoll_service_poll(apic_id);
        crate::watchdog::check_hang_injection(apic_id);
        unsafe { asm!("hlt"); }
    }
}

#[inline]
unsafe fn lapic_write(lapic_base: u64, offset: u64, val: u32) {
    core::ptr::write_volatile((lapic_base + offset) as *mut u32, val);
}

#[inline]
unsafe fn lapic_read(lapic_base: u64, offset: u64) -> u32 {
    core::ptr::read_volatile((lapic_base + offset) as *const u32)
}

unsafe fn delay_cycles(cycles: u64) {
    let lo: u32;
    let hi: u32;
    asm!("rdtsc", out("eax") lo, out("edx") hi, options(nomem, nostack));
    let start = ((hi as u64) << 32) | (lo as u64);
    loop {
        let l: u32;
        let h: u32;
        asm!("rdtsc", out("eax") l, out("edx") h, options(nomem, nostack));
        let now = ((h as u64) << 32) | (l as u64);
        if now.wrapping_sub(start) >= cycles {
            break;
        }
    }
}

pub fn boot_all_cores(acpi: &AcpiInfo) -> usize {
    let lapic = acpi.local_apic_addr;
    if lapic == 0 || acpi.cores.len() <= 1 {
        return 1;
    }

    unsafe {
        // 1. Descobre o APIC_ID do núcleo atual (BSP) lendo LAPIC ID (offset 0x20)
        let bsp_apic_id = (lapic_read(lapic, 0x20) >> 24) as u8;

        // 2. Copia o código do Trampoline para 0x8000
        let start_ptr = ap_trampoline_start as *const u8;
        let len = (ap_trampoline_end as *const () as usize)
            - (ap_trampoline_start as *const () as usize);
        core::ptr::copy_nonoverlapping(start_ptr, TRAMPOLINE_ADDR as *mut u8, len);

        // 3. Monta a GDT temporária de transição em 0x8230 e GDTR em 0x8220
        let gdt = TRAMPOLINE_GDT as *mut u64;
        *gdt.add(0) = 0;                   // 0x00: Null
        *gdt.add(1) = 0x00CF9A000000FFFF;  // 0x08: 32-bit Code
        *gdt.add(2) = 0x00209A0000000000;  // 0x10: 64-bit Code
        *gdt.add(3) = 0x00CF92000000FFFF;  // 0x18: 32-bit Data

        let gdtr = TRAMPOLINE_GDTR as *mut u16;
        core::ptr::write_unaligned(gdtr, 31); // limit = 4*8 - 1
        core::ptr::write_unaligned((TRAMPOLINE_GDTR + 2) as *mut u64, TRAMPOLINE_GDT as u64);

        // Grava CR3 e endereço de ap_main
        let cr3: u64;
        asm!("mov {}, cr3", out(reg) cr3, options(nomem, nostack));
        core::ptr::write_volatile(TRAMPOLINE_DATA_CR3 as *mut u64, cr3);
        core::ptr::write_volatile(TRAMPOLINE_DATA_ENTRY as *mut u64, ap_main as *const () as u64);

        // 4. Acorda cada núcleo secundário (AP) via INIT + SIPI (vetor 0x08 -> 0x8000)
        for core in &acpi.cores {
            if core.apic_id == bsp_apic_id {
                continue;
            }

            // Aloca 16 KB (4 frames de 4 KB) para a stack exclusiva deste núcleo
            let mut stack_base = 0u64;
            for f in 0..4 {
                if let Some(addr) = mem::alloc_frame() {
                    if f == 0 {
                        stack_base = addr;
                    }
                }
            }
            let ap_stack_top = stack_base + 4 * 4096;
            if (core.apic_id as usize) < 16 {
                (*core::ptr::addr_of_mut!(AP_STACK_TOPS))[core.apic_id as usize] = ap_stack_top;
            }

            core::ptr::write_volatile(TRAMPOLINE_DATA_STACK as *mut u64, ap_stack_top);
            core::ptr::write_volatile(TRAMPOLINE_DATA_APIC_ID as *mut u64, core.apic_id as u64);
            AP_ACK.store(false, Ordering::Release);

            let icr_hi = (core.apic_id as u32) << 24;

            // INIT IPI
            lapic_write(lapic, 0x310, icr_hi);
            lapic_write(lapic, 0x300, 0x0000_4500);
            delay_cycles(10_000_000); // ~3-5 ms

            // SIPI (Startup IPI, vetor 0x08 = 0x8000) - até 2 tentativas conforme manual Intel
            for _ in 0..2 {
                lapic_write(lapic, 0x310, icr_hi);
                lapic_write(lapic, 0x300, 0x0000_4608);
                for _ in 0..20 {
                    if AP_ACK.load(Ordering::Acquire) {
                        break;
                    }
                    delay_cycles(1_000_000);
                }
                if AP_ACK.load(Ordering::Acquire) {
                    break;
                }
            }
        }
    }

    ACTIVE_CPUS.load(Ordering::SeqCst)
}

pub fn active_cpus() -> usize {
    ACTIVE_CPUS.load(Ordering::SeqCst)
}
