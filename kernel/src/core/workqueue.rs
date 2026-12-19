use crate::arch::apic;
use core::sync::atomic::{AtomicU64, Ordering};

const MAX_CORES: usize = 16;

static CORE_TICKS: [AtomicU64; MAX_CORES] = [
    AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0),
    AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0),
    AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0),
    AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0),
];

#[inline]
pub fn on_lapic_tick() {
    let id = apic::current_apic_id();
    if id < MAX_CORES {
        CORE_TICKS[id].fetch_add(1, Ordering::Relaxed);
    }
}

pub fn get_core_ticks(apic_id: usize) -> u64 {
    if apic_id < MAX_CORES {
        CORE_TICKS[apic_id].load(Ordering::Relaxed)
    } else {
        0
    }
}
