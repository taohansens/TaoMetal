#![allow(dead_code)]

use crate::arch::smp;

#[derive(Copy, Clone, PartialEq, Eq)]
pub enum WorkloadClass {
    CpuBound,
    MemoryBound,
}

/// Classifica uma carga pela latência real por operação (ns/op) e define o limite de núcleos
/// ideal para maximizar throughput sem saturar o barramento de memória.
pub fn classify_latency(ns_per_op: u64) -> WorkloadClass {
    if ns_per_op < 15 {
        WorkloadClass::CpuBound
    } else {
        WorkloadClass::MemoryBound
    }
}

pub fn recommended_cores(class: WorkloadClass) -> usize {
    let total = smp::active_cpus();
    match class {
        WorkloadClass::CpuBound => total,
        WorkloadClass::MemoryBound => total.min(2),
    }
}
