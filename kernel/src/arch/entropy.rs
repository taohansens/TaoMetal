#![allow(dead_code)]

use crate::arch::tsc;
use core::arch::asm;

#[inline]
unsafe fn outb(port: u16, val: u8) {
    asm!("out dx, al", in("dx") port, in("al") val, options(nomem, nostack, preserves_flags));
}

#[inline]
unsafe fn inb(port: u16) -> u8 {
    let val: u8;
    asm!("in al, dx", out("al") val, in("dx") port, options(nomem, nostack, preserves_flags));
    val
}

pub fn has_rdrand() -> bool {
    let ecx: u32;
    unsafe {
        asm!(
            "push rbx",
            "mov eax, 1",
            "cpuid",
            "pop rbx",
            out("ecx") ecx,
            out("eax") _,
            out("edx") _,
            options(nomem, preserves_flags)
        );
    }
    (ecx & (1 << 30)) != 0
}

/// Gera 64 bits de entropia criptográfica direto do hardware (`RDRAND`) com fallback para TSC.
pub fn random_u64() -> u64 {
    if has_rdrand() {
        for _ in 0..10 {
            let val: u64;
            let ok: u8;
            unsafe {
                asm!(
                    "rdrand {0}",
                    "setc {1}",
                    out(reg) val,
                    out(reg_byte) ok,
                    options(nomem, nostack)
                );
            }
            if ok != 0 {
                return val;
            }
        }
    }
    let t = tsc::read_tsc();
    t.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (t >> 17)
}

pub fn random_bytes(buf: &mut [u8]) {
    let mut i = 0;
    while i < buf.len() {
        let r = random_u64().to_le_bytes();
        let take = (buf.len() - i).min(8);
        buf[i..i + take].copy_from_slice(&r[..take]);
        i += take;
    }
}

#[derive(Copy, Clone)]
pub struct RtcTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

unsafe fn cmos_read(reg: u8) -> u8 {
    outb(0x70, reg);
    inb(0x71)
}

fn bcd_to_bin(val: u8) -> u8 {
    (val & 0x0F) + ((val >> 4) * 10)
}

/// Lê data e hora reais do CMOS RTC (`0x70`/`0x71`) — necessário para validar certificados X.509 no TLS.
pub fn read_rtc() -> RtcTime {
    unsafe {
        while (cmos_read(0x0A) & 0x80) != 0 {
            core::hint::spin_loop();
        }
        let mut sec = cmos_read(0x00);
        let mut min = cmos_read(0x02);
        let mut hour = cmos_read(0x04);
        let mut day = cmos_read(0x07);
        let mut mon = cmos_read(0x08);
        let mut year = cmos_read(0x09);
        let reg_b = cmos_read(0x0B);

        if (reg_b & 0x04) == 0 {
            sec = bcd_to_bin(sec);
            min = bcd_to_bin(min);
            hour = bcd_to_bin(hour & 0x7F) | (hour & 0x80);
            day = bcd_to_bin(day);
            mon = bcd_to_bin(mon);
            year = bcd_to_bin(year);
        }

        RtcTime {
            year: 2000 + (year as u16),
            month: mon,
            day,
            hour: hour & 0x7F,
            minute: min,
            second: sec,
        }
    }
}

pub struct HwRng;

impl rand_core::RngCore for HwRng {
    fn next_u32(&mut self) -> u32 {
        random_u64() as u32
    }

    fn next_u64(&mut self) -> u64 {
        random_u64()
    }

    fn fill_bytes(&mut self, dest: &mut [u8]) {
        random_bytes(dest);
    }

    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), rand_core::Error> {
        random_bytes(dest);
        Ok(())
    }
}

impl rand_core::CryptoRng for HwRng {}
