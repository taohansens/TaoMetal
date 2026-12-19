#![no_std]
#![forbid(unsafe_code)] // Segurança garantida pelo compilador: zero ponteiros crus, zero asm!

extern crate alloc;

use alloc::vec::Vec;

/// Buffer isolado transferido por posse (Ownership Transfer) sem cópia de memória.
pub struct SipBuffer {
    pub bytes: Vec<u8>,
}

/// Processo Isolado por Software (SIP): recebe posse exclusiva do buffer de 1 MB,
/// processa em segurança absoluta (sem MMU/Ring 3) e devolve a posse ao chamador.
pub fn process_zero_copy(mut buf: SipBuffer) -> (SipBuffer, u64) {
    let mut checksum: u64 = 0;
    for &b in buf.bytes.iter().step_by(64) {
        checksum = checksum.wrapping_add(b as u64);
    }
    if !buf.bytes.is_empty() {
        buf.bytes[0] = buf.bytes[0].wrapping_add(1);
    }
    (buf, checksum)
}
