use crate::tsc;
use alloc::vec;
use tao_sip_worker::SipBuffer;

pub struct SipBenchResult {
    pub copy_us: u64,
    pub zero_copy_us: u64,
    pub checksum: u64,
}

/// Compara 100 transferências de um buffer de 1 MB:
/// 1) Cópia tradicional (estilo POSIX read/write entre espaços isolados)
/// 2) Transferência de Posse (Zero-Copy Ownership) para um SIP `#![forbid(unsafe_code)]`
pub fn run_sip_benchmark() -> SipBenchResult {
    const BUF_SIZE: usize = 1024 * 1024; // 1 MB
    const ITERS: usize = 100;

    let src = vec![0x42u8; BUF_SIZE];
    let mut dst = vec![0u8; BUF_SIZE];

    // 1. Modelo Tradicional: precisa copiar 1 MB na ida (100 MB totais!)
    let t0 = tsc::read_tsc();
    let mut copy_sum = 0u64;
    for _ in 0..ITERS {
        dst.copy_from_slice(&src);
        for &b in dst.iter().step_by(64) {
            copy_sum = copy_sum.wrapping_add(b as u64);
        }
        core::hint::black_box(&dst);
    }
    let copy_us = tsc::cycles_to_us(tsc::read_tsc().saturating_sub(t0));

    // 2. Modelo SIP Rust (#![forbid(unsafe_code)]): move a posse do ponteiro sem copiar 1 byte!
    let mut sip_buf = SipBuffer { bytes: src };
    let t1 = tsc::read_tsc();
    let mut zero_sum = 0u64;
    for _ in 0..ITERS {
        let (returned_buf, csum) = tao_sip_worker::process_zero_copy(sip_buf);
        sip_buf = returned_buf;
        zero_sum = zero_sum.wrapping_add(csum);
    }
    let zero_copy_us = tsc::cycles_to_us(tsc::read_tsc().saturating_sub(t1));

    SipBenchResult {
        copy_us,
        zero_copy_us,
        checksum: copy_sum ^ zero_sum,
    }
}
