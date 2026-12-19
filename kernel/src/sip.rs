use crate::tsc;
use alloc::vec;
use tao_sip_worker::SipBuffer;

pub struct SipResult {
    pub zero_copy_us: u64,
    pub checksum: u64,
}

/// Executa 100 transferências Zero-Copy de um buffer de 1 MB para um SIP `#![forbid(unsafe_code)]`.
pub fn run_sip_zero_copy() -> SipResult {
    const BUF_SIZE: usize = 1024 * 1024; // 1 MB
    const ITERS: usize = 100;

    let mut sip_buf = SipBuffer {
        bytes: vec![0x42u8; BUF_SIZE],
    };
    let t0 = tsc::read_tsc();
    let mut zero_sum = 0u64;
    for _ in 0..ITERS {
        let (returned_buf, csum) = tao_sip_worker::process_zero_copy(sip_buf);
        sip_buf = returned_buf;
        zero_sum = zero_sum.wrapping_add(csum);
    }
    let zero_copy_us = tsc::cycles_to_us(tsc::read_tsc().saturating_sub(t0));

    SipResult {
        zero_copy_us,
        checksum: zero_sum,
    }
}
