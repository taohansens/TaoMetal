use crate::core::mem;
use core::arch::asm;
use tao_common::BootInfo;

const IA32_PAT: u32 = 0x0000_0277;
const IA32_EFER: u32 = 0xC000_0080;

const PAGE_PRESENT: u64 = 1 << 0;
const PAGE_WRITABLE: u64 = 1 << 1;
#[allow(dead_code)]
const PAGE_USER: u64 = 1 << 2;
const PAGE_PWT: u64 = 1 << 3;
const PAGE_PCD: u64 = 1 << 4;
const PAGE_HUGE_2M: u64 = 1 << 7;
const PAGE_GLOBAL: u64 = 1 << 8;
const PAGE_PAT_HUGE: u64 = 1 << 12; // Bit PAT em Huge Pages de 2 MB
const PAGE_NX: u64 = 1 << 63;       // No-Execute (requer IA32_EFER.NXE = 1)

pub struct PagingSummary {
    pub pml4_phys: u64,
    pub mapped_gb: u64,
    pub wc_enabled: bool,
    pub nxe_enabled: bool,
    pub guard_page_addr: u64,
}

static mut KERNEL_PML4_PHYS: u64 = 0;
static mut KERNEL_PDPT_PHYS: u64 = 0;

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

/// Habilita IA32_EFER.NXE (bit 11 = No-Execute) no núcleo atual.
pub unsafe fn enable_nxe() {
    let mut efer = rdmsr(IA32_EFER);
    efer |= 1 << 11;
    wrmsr(IA32_EFER, efer);
}

/// Constrói tabelas de paginação próprias (PML4 -> PDPT -> PD com Huge Pages de 2 MB),
/// ativa NXE (No-Execute) no Heap/Stack, cria uma Guard Page de 4 KB abaixo da Kernel Stack,
/// ativa Write-Combining no Framebuffer GOP e troca CR3.
pub fn init(info: &BootInfo, heap_start: u64, heap_size: u64) -> PagingSummary {
    unsafe {
        enable_nxe();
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
        core::ptr::write_bytes(pml4_addr as *mut u8, 0, 4096);
        core::ptr::write_bytes(pdpt_addr as *mut u8, 0, 4096);

        let pml4 = pml4_addr as *mut u64;
        let pdpt = pdpt_addr as *mut u64;

        *pml4.add(0) = pdpt_addr | PAGE_PRESENT | PAGE_WRITABLE;

        let fb_start = info.framebuffer.addr & !0x1F_FFFF;
        let fb_limit = (fb_end + 0x1F_FFFF) & !0x1F_FFFF;

        // Guard Page de 4 KB logo abaixo dos 64 KB da Kernel Stack
        let stack_bottom = info.kernel_stack_top.saturating_sub(64 * 1024);
        let guard_page_addr = stack_bottom.saturating_sub(4096) & !0xFFF;
        let guard_2m_base = guard_page_addr & !0x1F_FFFF;

        let heap_end = heap_start + heap_size;

        for gb in 0..num_gbs {
            let pd_addr = mem::alloc_frame().expect("Sem frame para PD");
            let pd = pd_addr as *mut u64;
            *pdpt.add(gb as usize) = pd_addr | PAGE_PRESENT | PAGE_WRITABLE;

            for i in 0..512u64 {
                let phys = (gb * 512 + i) * 0x20_0000;
                if phys == guard_2m_base && guard_page_addr != 0 {
                    // Divide este bloco de 2 MB em 512 páginas de 4 KB para inserir a Guard Page!
                    let pt_addr = mem::alloc_frame().expect("Sem frame para PT Guard");
                    let pt = pt_addr as *mut u64;
                    for p in 0..512u64 {
                        let p_addr = phys + p * 4096;
                        if p_addr == guard_page_addr {
                            // Guard Page: não-mapeada (0) -> qualquer stack overflow dispara #PF!
                            *pt.add(p as usize) = 0;
                        } else if p_addr >= stack_bottom && p_addr < info.kernel_stack_top {
                            // Páginas da Stack: NX (No-Execute)
                            *pt.add(p as usize) = p_addr | PAGE_PRESENT | PAGE_WRITABLE | PAGE_GLOBAL | PAGE_NX;
                        } else {
                            *pt.add(p as usize) = p_addr | PAGE_PRESENT | PAGE_WRITABLE | PAGE_GLOBAL;
                        }
                    }
                    *pd.add(i as usize) = pt_addr | PAGE_PRESENT | PAGE_WRITABLE;
                    continue;
                }

                let flags = if phys >= fb_start && phys < fb_limit && info.framebuffer.addr != 0 {
                    // Framebuffer GOP: Write-Combining (PAT4) + NX
                    PAGE_PRESENT | PAGE_WRITABLE | PAGE_HUGE_2M | PAGE_PAT_HUGE | PAGE_GLOBAL | PAGE_NX
                } else if phys == 0xFEC0_0000 || phys == 0xFEE0_0000 {
                    // IOAPIC / LAPIC MMIO: Uncacheable (PWT | PCD) + NX
                    PAGE_PRESENT | PAGE_WRITABLE | PAGE_PWT | PAGE_PCD | PAGE_HUGE_2M | PAGE_GLOBAL | PAGE_NX
                } else if phys >= heap_start && phys + 0x20_0000 <= heap_end {
                    // Kernel Heap: Write-Back + No-Execute (NX)
                    PAGE_PRESENT | PAGE_WRITABLE | PAGE_HUGE_2M | PAGE_GLOBAL | PAGE_NX
                } else {
                    // RAM Normal / Código do Kernel: Write-Back + Executável
                    PAGE_PRESENT | PAGE_WRITABLE | PAGE_HUGE_2M | PAGE_GLOBAL
                };
                *pd.add(i as usize) = phys | flags;
            }
        }

        // Troca CR3 para as tabelas próprias do TaoOS!
        *core::ptr::addr_of_mut!(KERNEL_PML4_PHYS) = pml4_addr;
        *core::ptr::addr_of_mut!(KERNEL_PDPT_PHYS) = pdpt_addr;
        asm!("mov cr3, {}", in(reg) pml4_addr, options(nostack));

        PagingSummary {
            pml4_phys: pml4_addr,
            mapped_gb: num_gbs,
            wc_enabled: info.framebuffer.addr != 0,
            nxe_enabled: true,
            guard_page_addr,
        }
    }
}

/// Mapeia páginas isoladas em Ring 3 no endereço virtual `0x10_0000_0000` (PDPT[64]).
#[allow(dead_code)]
pub fn map_user_sandbox(code_phys: u64, ring_phys: u64, stack_phys: u64) {
    unsafe {
        let pml4_addr = *core::ptr::addr_of!(KERNEL_PML4_PHYS);
        let pdpt_addr = *core::ptr::addr_of!(KERNEL_PDPT_PHYS);
        if pml4_addr == 0 || pdpt_addr == 0 {
            return;
        }
        let pml4 = pml4_addr as *mut u64;
        let pdpt = pdpt_addr as *mut u64;

        *pml4.add(0) |= PAGE_USER;

        let pd_addr = mem::alloc_frame().expect("Sem frame para User PD");
        let pt_addr = mem::alloc_frame().expect("Sem frame para User PT");
        core::ptr::write_bytes(pd_addr as *mut u8, 0, 4096);
        core::ptr::write_bytes(pt_addr as *mut u8, 0, 4096);
        *pdpt.add(64) = pd_addr | PAGE_PRESENT | PAGE_WRITABLE | PAGE_USER;

        let pd = pd_addr as *mut u64;
        *pd.add(0) = pt_addr | PAGE_PRESENT | PAGE_WRITABLE | PAGE_USER;

        let pt = pt_addr as *mut u64;
        *pt.add(0) = code_phys | PAGE_PRESENT | PAGE_USER;
        *pt.add(1) = ring_phys | PAGE_PRESENT | PAGE_WRITABLE | PAGE_USER | PAGE_NX;
        *pt.add(2) = 0;
        *pt.add(3) = stack_phys | PAGE_PRESENT | PAGE_WRITABLE | PAGE_USER | PAGE_NX;

        asm!("mov cr3, {}", in(reg) pml4_addr, options(nostack));
    }
}

pub fn kernel_pml4() -> u64 {
    unsafe { *core::ptr::addr_of!(KERNEL_PML4_PHYS) }
}

/// Cria uma `PML4` isolada para um processo Ring 3: clona o espaço do kernel e cria
/// `PDPT[64]` (`0x10_0000_0000`) privado apontando para `code_phys`, `data_phys`, `stack_phys`.
pub fn create_user_pml4(code_phys: u64, data_phys: u64, stack_phys: u64) -> u64 {
    unsafe {
        let k_pml4 = *core::ptr::addr_of!(KERNEL_PML4_PHYS);
        let k_pdpt = *core::ptr::addr_of!(KERNEL_PDPT_PHYS);

        let u_pml4 = mem::alloc_frame().expect("Sem frame User PML4");
        let u_pdpt = mem::alloc_frame().expect("Sem frame User PDPT");
        let u_pd = mem::alloc_frame().expect("Sem frame User PD");
        let u_pt = mem::alloc_frame().expect("Sem frame User PT");

        core::ptr::copy_nonoverlapping(k_pml4 as *const u8, u_pml4 as *mut u8, 4096);
        core::ptr::copy_nonoverlapping(k_pdpt as *const u8, u_pdpt as *mut u8, 4096);
        core::ptr::write_bytes(u_pd as *mut u8, 0, 4096);
        core::ptr::write_bytes(u_pt as *mut u8, 0, 4096);

        let pml4 = u_pml4 as *mut u64;
        *pml4.add(0) = u_pdpt | PAGE_PRESENT | PAGE_WRITABLE | PAGE_USER;

        let pdpt = u_pdpt as *mut u64;
        *pdpt.add(64) = u_pd | PAGE_PRESENT | PAGE_WRITABLE | PAGE_USER;

        let pd = u_pd as *mut u64;
        *pd.add(0) = u_pt | PAGE_PRESENT | PAGE_WRITABLE | PAGE_USER;

        let pt = u_pt as *mut u64;
        *pt.add(0) = code_phys | PAGE_PRESENT | PAGE_USER;
        *pt.add(1) = data_phys | PAGE_PRESENT | PAGE_WRITABLE | PAGE_USER | PAGE_NX;
        *pt.add(2) = 0; // Guard Page!
        *pt.add(3) = stack_phys | PAGE_PRESENT | PAGE_WRITABLE | PAGE_USER | PAGE_NX;

        u_pml4
    }
}

/// Mapeia 16 páginas de 4 KB (64 KB) em `0x20_0000_0000` (PDPT[128]) para Snapshotting CoW.
#[allow(dead_code)]
pub fn map_cow_region(phys_pages: &[u64; 16]) -> *mut u64 {
    unsafe {
        let pml4_addr = *core::ptr::addr_of!(KERNEL_PML4_PHYS);
        let pdpt_addr = *core::ptr::addr_of!(KERNEL_PDPT_PHYS);
        let pdpt = pdpt_addr as *mut u64;

        let pd_addr = mem::alloc_frame().expect("Sem frame para CoW PD");
        let pt_addr = mem::alloc_frame().expect("Sem frame para CoW PT");
        *pdpt.add(128) = pd_addr | PAGE_PRESENT | PAGE_WRITABLE;

        let pd = pd_addr as *mut u64;
        *pd.add(0) = pt_addr | PAGE_PRESENT | PAGE_WRITABLE;

        let pt = pt_addr as *mut u64;
        for (i, &phys) in phys_pages.iter().enumerate() {
            *pt.add(i) = phys | PAGE_PRESENT | PAGE_WRITABLE | PAGE_NX;
        }

        asm!("mov cr3, {}", in(reg) pml4_addr, options(nostack));
        pt
    }
}

/// Prepara uma janela virtual `0x30_0000_0000` (PDPT[192]) com `pages` entradas inicialmente
/// não-mapeadas (`0`) para Demand Paging + Persistência via `#PF` e bits `Dirty`.
pub fn alloc_mmap_pt(pages: usize) -> *mut u64 {
    unsafe {
        let pml4_addr = *core::ptr::addr_of!(KERNEL_PML4_PHYS);
        let pdpt_addr = *core::ptr::addr_of!(KERNEL_PDPT_PHYS);
        let pdpt = pdpt_addr as *mut u64;

        let pd_addr = mem::alloc_frame().expect("Sem frame para MMAP PD");
        let pt_addr = mem::alloc_frame().expect("Sem frame para MMAP PT");
        core::ptr::write_bytes(pd_addr as *mut u8, 0, 4096);
        core::ptr::write_bytes(pt_addr as *mut u8, 0, 4096);

        *pdpt.add(192) = pd_addr | PAGE_PRESENT | PAGE_WRITABLE;
        let pd = pd_addr as *mut u64;
        *pd.add(0) = pt_addr | PAGE_PRESENT | PAGE_WRITABLE;

        let pt = pt_addr as *mut u64;
        for i in 0..pages.min(512) {
            *pt.add(i) = 0;
        }
        asm!("mov cr3, {}", in(reg) pml4_addr, options(nostack));
        pt
    }
}

/// Garante que qualquer endereço MMIO físico 64-bits (inclusive > 512 GB, ex: `0x3800_0000_0000`)
/// esteja mapeado como Uncacheable (PWT | PCD | NX) usando Huge Page de 2 MB em `PML4 -> PDPT -> PD`.
pub fn ensure_mmio_mapped(phys_addr: u64) {
    unsafe {
        let pml4_addr = *core::ptr::addr_of!(KERNEL_PML4_PHYS);
        if pml4_addr == 0 {
            return;
        }
        let base_2m = phys_addr & !0x1F_FFFF;
        let pml4_idx = ((base_2m >> 39) & 0x1FF) as usize;
        let pdpt_idx = ((base_2m >> 30) & 0x1FF) as usize;
        let pd_idx = ((base_2m >> 21) & 0x1FF) as usize;

        let pml4 = pml4_addr as *mut u64;
        let pdpt_addr = if (*pml4.add(pml4_idx) & PAGE_PRESENT) == 0 {
            let new_pdpt = mem::alloc_frame().expect("Sem frame para MMIO PDPT");
            core::ptr::write_bytes(new_pdpt as *mut u8, 0, 4096);
            *pml4.add(pml4_idx) = new_pdpt | PAGE_PRESENT | PAGE_WRITABLE;
            new_pdpt
        } else {
            *pml4.add(pml4_idx) & 0x000F_FFFF_FFFF_F000
        };

        let pdpt = pdpt_addr as *mut u64;
        let pd_addr = if (*pdpt.add(pdpt_idx) & PAGE_PRESENT) == 0 {
            let new_pd = mem::alloc_frame().expect("Sem frame para MMIO PD");
            core::ptr::write_bytes(new_pd as *mut u8, 0, 4096);
            *pdpt.add(pdpt_idx) = new_pd | PAGE_PRESENT | PAGE_WRITABLE;
            new_pd
        } else {
            *pdpt.add(pdpt_idx) & 0x000F_FFFF_FFFF_F000
        };

        let pd = pd_addr as *mut u64;
        if (*pd.add(pd_idx) & PAGE_PRESENT) == 0 {
            *pd.add(pd_idx) = base_2m
                | PAGE_PRESENT
                | PAGE_WRITABLE
                | PAGE_HUGE_2M
                | PAGE_PWT
                | PAGE_PCD
                | PAGE_NX;
            asm!("mov cr3, {}", in(reg) pml4_addr, options(nostack));
        }
    }
}
