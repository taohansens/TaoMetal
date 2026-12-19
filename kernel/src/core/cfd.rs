#![allow(dead_code)]

use crate::arch::apic;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

pub type ComputeFn = extern "C" fn(*const u64, usize, u64) -> u64;

/// Cápsula de execução de 64 bytes (1 Cache Line) para despacho Compute-Follows-Data.
#[repr(C, align(64))]
struct ComputeCapsule {
    func: AtomicUsize,
    data_ptr: AtomicUsize,
    len: AtomicUsize,
    arg: AtomicU64,
    result: AtomicU64,
    ready: AtomicBool,
    done: AtomicBool,
}

impl ComputeCapsule {
    const fn empty() -> Self {
        Self {
            func: AtomicUsize::new(0),
            data_ptr: AtomicUsize::new(0),
            len: AtomicUsize::new(0),
            arg: AtomicU64::new(0),
            result: AtomicU64::new(0),
            ready: AtomicBool::new(false),
            done: AtomicBool::new(false),
        }
    }
}

static CAPSULE: ComputeCapsule = ComputeCapsule::empty();
static TARGET_APIC_ID: AtomicUsize = AtomicUsize::new(usize::MAX);

/// Executado pelo núcleo dono do dado quando recebe IPI direcionado `0x22`.
pub fn poll(apic_id: usize) {
    if apic_id != TARGET_APIC_ID.load(Ordering::Acquire) {
        return;
    }
    if CAPSULE.ready.load(Ordering::Acquire) {
        let fn_addr = CAPSULE.func.load(Ordering::Relaxed);
        let ptr = CAPSULE.data_ptr.load(Ordering::Relaxed) as *const u64;
        let len = CAPSULE.len.load(Ordering::Relaxed);
        let arg = CAPSULE.arg.load(Ordering::Relaxed);
        let func: ComputeFn = unsafe { core::mem::transmute(fn_addr) };
        let res = func(ptr, len, arg);
        CAPSULE.result.store(res, Ordering::Relaxed);
        CAPSULE.ready.store(false, Ordering::Relaxed);
        CAPSULE.done.store(true, Ordering::Release);
    }
}

/// Despacha uma função (64 bytes) via IPI direcionado para executar no núcleo dono do cache L1/L2.
pub fn dispatch(target_apic: usize, func: ComputeFn, data_ptr: *const u64, len: usize, arg: u64) -> u64 {
    if target_apic == apic::current_apic_id() {
        return func(data_ptr, len, arg);
    }
    TARGET_APIC_ID.store(target_apic, Ordering::Release);
    CAPSULE.done.store(false, Ordering::Release);
    CAPSULE.func.store(func as usize, Ordering::Relaxed);
    CAPSULE.data_ptr.store(data_ptr as usize, Ordering::Relaxed);
    CAPSULE.len.store(len, Ordering::Relaxed);
    CAPSULE.arg.store(arg, Ordering::Relaxed);
    CAPSULE.ready.store(true, Ordering::Release);

    unsafe { apic::send_ipi(target_apic, 0x22); }
    while !CAPSULE.done.load(Ordering::Acquire) {
        core::hint::spin_loop();
    }
    CAPSULE.result.load(Ordering::Relaxed)
}
