#![allow(dead_code)]

use core::arch::asm;
use core::sync::atomic::{AtomicBool, Ordering};

static SMEP_ON: AtomicBool = AtomicBool::new(false);
static SMAP_ON: AtomicBool = AtomicBool::new(false);
static UMIP_ON: AtomicBool = AtomicBool::new(false);

fn cpuid_7() -> (u32, u32) {
    let max_leaf: u32;
    unsafe {
        asm!(
            "push rbx",
            "mov eax, 0",
            "cpuid",
            "pop rbx",
            out("eax") max_leaf,
            out("ecx") _,
            out("edx") _,
            options(nomem, preserves_flags)
        );
    }
    if max_leaf < 7 {
        return (0, 0);
    }
    let ebx: u32;
    let ecx: u32;
    unsafe {
        asm!(
            "push rbx",
            "mov eax, 7",
            "xor ecx, ecx",
            "cpuid",
            "mov {ebx_out:e}, ebx",
            "pop rbx",
            ebx_out = out(reg) ebx,
            out("ecx") ecx,
            out("eax") _,
            out("edx") _,
            options(nomem, preserves_flags)
        );
    }
    (ebx, ecx)
}

pub struct SecurityReport {
    pub wp: bool,
    pub nxe: bool,
    pub smep: bool,
    pub smap: bool,
    pub umip: bool,
    pub rdrand: bool,
}

/// Ativa proteções de hardware x86_64 no silício:
/// - `CR0.WP` (Write Protect)
/// - `CR4.SMEP` (Supervisor Mode Execution Prevention: Ring 0 não executa código de Ring 3)
/// - `CR4.SMAP` (Supervisor Mode Access Prevention: Ring 0 só lê/escreve Ring 3 entre `stac`/`clac`)
/// - `CR4.UMIP` (User-Mode Instruction Prevention: bloqueia `sgdt`/`sidt`/`sldt`/`str` em Ring 3)
pub fn init() -> SecurityReport {
    let (ebx7, ecx7) = cpuid_7();
    let has_smep = (ebx7 & (1 << 7)) != 0;
    let has_smap = (ebx7 & (1 << 20)) != 0;
    let has_umip = (ecx7 & (1 << 2)) != 0;

    unsafe {
        let mut cr0: u64;
        asm!("mov {}, cr0", out(reg) cr0, options(nomem, nostack));
        cr0 |= 1 << 16; // CR0.WP
        asm!("mov cr0, {}", in(reg) cr0, options(nomem, nostack));

        let mut cr4: u64;
        asm!("mov {}, cr4", out(reg) cr4, options(nomem, nostack));
        if has_smep {
            cr4 |= 1 << 20;
            SMEP_ON.store(true, Ordering::Release);
        }
        if has_smap {
            cr4 |= 1 << 21;
            SMAP_ON.store(true, Ordering::Release);
        }
        if has_umip {
            cr4 |= 1 << 11;
            UMIP_ON.store(true, Ordering::Release);
        }
        asm!("mov cr4, {}", in(reg) cr4, options(nomem, nostack));
    }

    audit()
}

#[inline]
pub fn smap_enabled() -> bool {
    SMAP_ON.load(Ordering::Relaxed)
}

#[inline]
pub unsafe fn begin_user_access() {
    if smap_enabled() {
        asm!("stac", options(nomem, nostack));
    }
}

#[inline]
pub unsafe fn end_user_access() {
    if smap_enabled() {
        asm!("clac", options(nomem, nostack));
    }
}

pub fn audit() -> SecurityReport {
    let cr0: u64;
    let cr4: u64;
    let efer_lo: u32;
    unsafe {
        asm!("mov {}, cr0", out(reg) cr0, options(nomem, nostack));
        asm!("mov {}, cr4", out(reg) cr4, options(nomem, nostack));
        asm!("rdmsr", in("ecx") 0xC000_0080u32, out("eax") efer_lo, out("edx") _, options(nomem, nostack));
    }
    SecurityReport {
        wp: (cr0 & (1 << 16)) != 0,
        nxe: (efer_lo & (1 << 11)) != 0,
        smep: (cr4 & (1 << 20)) != 0,
        smap: (cr4 & (1 << 21)) != 0,
        umip: (cr4 & (1 << 11)) != 0,
        rdrand: crate::arch::entropy::has_rdrand(),
    }
}
