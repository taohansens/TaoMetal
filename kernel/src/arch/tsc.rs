use core::arch::asm;
use core::sync::atomic::{AtomicU64, Ordering};

static TSC_KHZ: AtomicU64 = AtomicU64::new(3_000_000); // Fallback 3.0 GHz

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

#[inline]
pub fn read_tsc() -> u64 {
    let lo: u32;
    let hi: u32;
    unsafe {
        asm!("rdtsc", out("eax") lo, out("edx") hi, options(nomem, nostack));
    }
    ((hi as u64) << 32) | (lo as u64)
}

/// Calibra a frequência real do RDTSC usando o Canal 2 do PIT (10 ms = 11.932 ticks de 1,193182 MHz).
pub fn calibrate() -> u64 {
    unsafe {
        // Habilita gate do PIT Channel 2 (porta 0x61 bit 0 = 1, bit 1 = 0 speaker off)
        let prev = inb(0x61);
        outb(0x61, (prev & 0xFD) | 0x01);

        // Canal 2, lobyte/hibyte, modo 0 (interrupt on terminal count)
        outb(0x43, 0xB0);
        let ticks: u16 = 11932; // ~10 ms exatos
        outb(0x42, (ticks & 0xFF) as u8);
        outb(0x42, (ticks >> 8) as u8);

        let t0 = read_tsc();
        // Bit 5 da porta 0x61 fica 1 quando o contador do Canal 2 chega a zero
        while (inb(0x61) & 0x20) == 0 {}
        let t1 = read_tsc();

        outb(0x61, prev);

        let delta = t1.saturating_sub(t0);
        let khz = (delta / 10).max(100_000); // Mínimo 100 MHz por segurança
        TSC_KHZ.store(khz, Ordering::Relaxed);
        khz
    }
}

pub fn mhz() -> u64 {
    TSC_KHZ.load(Ordering::Relaxed) / 1000
}

#[allow(dead_code)]
pub fn cycles_to_ns(cycles: u64) -> u64 {
    let khz = TSC_KHZ.load(Ordering::Relaxed);
    (cycles.saturating_mul(1_000_000)) / khz
}

#[allow(dead_code)]
pub fn cycles_to_us(cycles: u64) -> u64 {
    let khz = TSC_KHZ.load(Ordering::Relaxed);
    (cycles.saturating_mul(1_000)) / khz
}
