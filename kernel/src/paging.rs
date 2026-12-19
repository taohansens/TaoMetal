use crate::mem;
use core::arch::asm;
use tao_common::BootInfo;

const IA32_PAT: u32 = 0x0000_0277;

const PAGE_PRESENT: u64 = 1 << 0;
const PAGE_WRITABLE: u64 = 1 << 1;
const PAGE_PWT: u64 = 1 << 3;
const PAGE_PCD: u64 = 1 << 4;
const PAGE_HUGE_2M: u64 = 1 << 7;
const PAGE_GLOBAL: u64 = 1 << 8;
const PAGE_PAT_HUGE: u64 = 1 << 12; // Bit PAT em Huge Pages de 2 MB

pub struct PagingSummary {
    pub pml4_phys: u64,
    pub mapped_gb: u64,
    pub wc_enabled: bool,
}

#[inline]
unsafe fn rdmsr(msr: u32) -> u64 {
    let lo: u32;
    let hi: u32;
    asm!("rdmsr", in("ecx") msr, out("eax") lo, out("edx") hi, options(nomem, nostack));
    ((hi as u64) << 32) | (lo as u64)
}

#[inline]
unsafe fn wrmsr(msr: u32, val: u64) {
    asm!(
        "wrmsr",
        in("ecx") msr,
        in("eax") (val as u32),
        in("edx") ((val >> 32) as u32),
        options(nomem, nostack)
    );
}

/// Configura PAT4 = 0x01 (Write-Combining) na MSR IA32_PAT do núcleo atual.
pub unsafe fn setup_pat_wc() {
    let mut pat = rdmsr(IA32_PAT);
    // Byte 4 (bits 32..39) = PAT4 -> 0x01 (WC - Write-Combining)
    pat &= !(0xFFu64 << 32);
    pat |= 0x01u64 << 32;
    wrmsr(IA32_PAT, pat);
}

/// Constrói tabelas de paginação próprias (PML4 -> PDPT -> PD com Huge Pages de 2 MB),
/// ativa Write-Combining no Framebuffer GOP e Uncacheable em LAPIC/IOAPIC, e troca CR3.
pub fn init(info: &BootInfo) -> PagingSummary {
    unsafe {
        setup_pat_wc();

        // Habilita CR4.PGE (bit 7 = Global Pages) para reduzir TLB flushes
        let mut cr4: u64;
        asm!("mov {}, cr4", out(reg) cr4, options(nomem, nostack));
        cr4 |= 1 << 7;
        asm!("mov cr4, {}", in(reg) cr4, options(nomem, nostack));

        let mut max_addr = 0x1_0000_0000u64; // Mínimo 4 GB (cobre RAM baixa, GOP, LAPIC, IOAPIC)
        for i in 0..(info.region_count as usize).min(64) {
            let end = info.regions[i].start + info.regions[i].len;
            if end > max_addr {
                max_addr = end;
            }
        }
        let fb_end = info.framebuffer.addr.saturating_add(info.framebuffer.size);
        if fb_end > max_addr {
            max_addr = fb_end;
        }

        let num_gbs = ((max_addr + 0x3FFF_FFFF) / 0x4000_0000).max(4).min(64);
        let pml4_addr = mem::alloc_frame().expect("Sem frame para PML4");
        let pdpt_addr = mem::alloc_frame().expect("Sem frame para PDPT");

        let pml4 = pml4_addr as *mut u64;
        let pdpt = pdpt_addr as *mut u64;

        *pml4.add(0) = pdpt_addr | PAGE_PRESENT | PAGE_WRITABLE;

        let fb_start = info.framebuffer.addr & !0x1F_FFFF;
        let fb_limit = (fb_end + 0x1F_FFFF) & !0x1F_FFFF;

        for gb in 0..num_gbs {
            let pd_addr = mem::alloc_frame().expect("Sem frame para PD");
            let pd = pd_addr as *mut u64;
            *pdpt.add(gb as usize) = pd_addr | PAGE_PRESENT | PAGE_WRITABLE;

            for i in 0..512u64 {
                let phys = (gb * 512 + i) * 0x20_0000;
                let flags = if phys >= fb_start && phys < fb_limit && info.framebuffer.addr != 0 {
                    // Framebuffer GOP: Write-Combining (PAT4) + Huge Page 2MB
                    PAGE_PRESENT | PAGE_WRITABLE | PAGE_HUGE_2M | PAGE_PAT_HUGE | PAGE_GLOBAL
                } else if phys == 0xFEC0_0000 || phys == 0xFEE0_0000 {
                    // IOAPIC / LAPIC MMIO: Uncacheable (PWT | PCD)
                    PAGE_PRESENT | PAGE_WRITABLE | PAGE_PWT | PAGE_PCD | PAGE_HUGE_2M | PAGE_GLOBAL
                } else {
                    // RAM Normal: Write-Back + Huge Page 2MB + Global
                    PAGE_PRESENT | PAGE_WRITABLE | PAGE_HUGE_2M | PAGE_GLOBAL
                };
                *pd.add(i as usize) = phys | flags;
            }
        }

        // Troca CR3 para as tabelas próprias do TaoOS!
        asm!("mov cr3, {}", in(reg) pml4_addr, options(nostack));

        PagingSummary {
            pml4_phys: pml4_addr,
            mapped_gb: num_gbs,
            wc_enabled: info.framebuffer.addr != 0,
        }
    }
}
