use crate::idt::NmiHardwareFrame;
use crate::{apic, smp, tsc};
use core::arch::asm;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

static TARGET_HANG_APIC: AtomicUsize = AtomicUsize::new(usize::MAX);
static CORE_ENTERED_HANG: AtomicBool = AtomicBool::new(false);
static RECOVER_ARMED: AtomicBool = AtomicBool::new(false);
static CORE_HEALED: AtomicBool = AtomicBool::new(false);
static CAPTURED_HANG_RIP: AtomicU64 = AtomicU64::new(0);

/// Executado no núcleo alvo quando o teste `watchdog` injeta um travamento `cli; loop {}`
pub fn check_hang_injection(apic_id: usize) {
    if TARGET_HANG_APIC.load(Ordering::Acquire) != apic_id {
        return;
    }
    TARGET_HANG_APIC.store(usize::MAX, Ordering::Release);
    CORE_ENTERED_HANG.store(true, Ordering::Release);

    // Simula um deadlock catastrófico: desabilita interrupções (`cli`) e trava em loop infinito!
    // Nenhum timer ou IRQ normal consegue tirar este núcleo daqui — apenas uma NMI!
    unsafe {
        asm!("cli");
        loop {
            core::hint::spin_loop();
        }
    }
}

/// Handler da NMI (Vetor 2) executado dentro do núcleo travado!
pub fn on_nmi(frame: &mut NmiHardwareFrame) {
    let apic_id = apic::current_apic_id();
    if RECOVER_ARMED.swap(false, Ordering::AcqRel) {
        CAPTURED_HANG_RIP.store(frame.rip, Ordering::Relaxed);
        let stack_top = smp::get_ap_stack_top(apic_id);
        if stack_top != 0 {
            frame.rip = smp::ap_recovery_entry as *const () as u64;
            frame.rflags |= 0x200; // Reabilita IF=1 no iretq!
            frame.rsp = stack_top;
        }
    }
}

pub fn mark_healed() {
    CORE_HEALED.store(true, Ordering::Release);
}

pub struct WatchdogResult {
    pub target_apic: usize,
    pub hang_rip: u64,
    pub heal_us: u64,
    pub healed: bool,
}

pub fn run_nmi_watchdog_demo(target_apic: usize) -> WatchdogResult {
    CORE_ENTERED_HANG.store(false, Ordering::Relaxed);
    CORE_HEALED.store(false, Ordering::Relaxed);
    RECOVER_ARMED.store(false, Ordering::Relaxed);
    CAPTURED_HANG_RIP.store(0, Ordering::Relaxed);

    // 1. Injeta o travamento `cli; loop {}` no núcleo alvo e acorda ele
    TARGET_HANG_APIC.store(target_apic, Ordering::Release);
    unsafe { apic::wake_all_aps(); }

    while !CORE_ENTERED_HANG.load(Ordering::Acquire) {
        core::hint::spin_loop();
    }

    // 2. Dispara NMI pelo LAPIC para resgatar o núcleo travado!
    let t0 = tsc::read_tsc();
    RECOVER_ARMED.store(true, Ordering::Release);
    unsafe { apic::send_nmi(target_apic); }

    for _ in 0..10_000_000 {
        if CORE_HEALED.load(Ordering::Acquire) {
            break;
        }
        core::hint::spin_loop();
    }
    let heal_us = tsc::cycles_to_us(tsc::read_tsc().saturating_sub(t0));

    WatchdogResult {
        target_apic,
        hang_rip: CAPTURED_HANG_RIP.load(Ordering::Relaxed),
        heal_us,
        healed: CORE_HEALED.load(Ordering::Acquire),
    }
}
