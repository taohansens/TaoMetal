#![allow(dead_code)]

use crate::arch::idt::NmiHardwareFrame;
use crate::arch::apic; 
use crate::arch::smp; 
use core::sync::atomic::{AtomicBool, Ordering};

static RECOVER_ARMED: AtomicBool = AtomicBool::new(false);

/// Handler da NMI (Vetor 2): se um núcleo secundário receber NMI de resgate,
/// redireciona seu `IRETQ` para `ap_recovery_entry` restaurando stack e `IF=1`.
pub fn on_nmi(frame: &mut NmiHardwareFrame) {
    let apic_id = apic::current_apic_id();
    if RECOVER_ARMED.swap(false, Ordering::AcqRel) {
        let stack_top = smp::get_ap_stack_top(apic_id);
        if stack_top != 0 {
            frame.rip = smp::ap_recovery_entry as *const () as u64;
            frame.rflags |= 0x200;
            frame.rsp = stack_top;
        }
    }
}

/// Dispara NMI direcionada para resgatar um núcleo secundário travado.
pub fn recover_core(target_apic: usize) {
    RECOVER_ARMED.store(true, Ordering::Release);
    unsafe { apic::send_nmi(target_apic); }
}
