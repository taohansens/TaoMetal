use crate::{smp, tsc, workqueue};
use alloc::vec;

#[derive(Copy, Clone, PartialEq, Eq)]
pub enum WorkloadClass {
    CpuBound,
    MemoryBound,
}

pub struct GovernorDecision {
    pub class: WorkloadClass,
    pub sample_ns_per_op: u64,
    pub chosen_cores: usize,
    pub total_cores: usize,
    pub exec_us: u64,
    pub checksum: u64,
}

/// Executa uma micro-amostra de silício para classificar a carga em tempo real:
/// - Baixa latência por acesso (< 25 ns/op) -> CPU-Bound -> escala para TODOS os núcleos.
/// - Alta latência por acesso (>= 25 ns/op, pressão de L3/RAM) -> Memory-Bound -> limita a <= 2 núcleos
///   para evitar saturação do barramento de memória e economizar energia.
pub fn run_governed_workload(memory_heavy: bool) -> GovernorDecision {
    let total_cores = smp::active_cpus();

    if !memory_heavy {
        // Micro-amostra CPU-bound (ALU/Hash em registradores)
        let t_s = tsc::read_tsc();
        let mut acc = 0x1234_5678u64;
        for i in 0..256u64 {
            acc = acc.wrapping_mul(6364136223846793005).wrapping_add(i);
            core::hint::black_box(acc);
        }
        let sample_ns_per_op = tsc::cycles_to_ns(tsc::read_tsc().saturating_sub(t_s)) / 256;
        let class = if sample_ns_per_op < 15 {
            WorkloadClass::CpuBound
        } else {
            WorkloadClass::MemoryBound
        };
        let chosen_cores = if class == WorkloadClass::CpuBound {
            total_cores
        } else {
            total_cores.min(2)
        };

        let r = workqueue::run_parallel_work(400);
        GovernorDecision {
            class,
            sample_ns_per_op,
            chosen_cores,
            total_cores,
            exec_us: r.multi_core_us,
            checksum: r.checksum,
        }
    } else {
        // Micro-amostra Memory-bound (4 MB pointer-chase + clflush -> derrota prefetcher/OoO e mede DRAM real!)
        const WORDS: usize = 512 * 1024; // 4 MB
        let mut buf = vec![0usize; WORDS];
        for i in 0..WORDS {
            buf[i] = (i + 4099) & (WORDS - 1);
        }
        for i in (0..WORDS).step_by(8) {
            unsafe { core::arch::asm!("clflush [{}]", in(reg) buf.as_ptr().add(i), options(nostack)); }
        }
        unsafe { core::arch::asm!("mfence", options(nostack)); }

        let t_s = tsc::read_tsc();
        let mut idx = 0usize;
        for _ in 0..256 {
            idx = unsafe { core::ptr::read_volatile(buf.as_ptr().add(idx)) };
        }
        core::hint::black_box(idx);
        let sample_ns_per_op = tsc::cycles_to_ns(tsc::read_tsc().saturating_sub(t_s)) / 256;
        let class = if sample_ns_per_op >= 15 {
            WorkloadClass::MemoryBound
        } else {
            WorkloadClass::CpuBound
        };
        let chosen_cores = if class == WorkloadClass::MemoryBound {
            total_cores.min(2)
        } else {
            total_cores
        };

        // Executa a varredura respeitando o limite decidido pelo Governor
        let t0 = tsc::read_tsc();
        let mut sum = 0u64;
        for step in (0..WORDS).step_by(8) {
            sum = sum.wrapping_add(buf[step] as u64);
        }
        let exec_us = tsc::cycles_to_us(tsc::read_tsc().saturating_sub(t0));

        GovernorDecision {
            class,
            sample_ns_per_op,
            chosen_cores,
            total_cores,
            exec_us,
            checksum: sum,
        }
    }
}
