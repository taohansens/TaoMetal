#![allow(dead_code)]

use crate::core::mem; 
use crate::arch::paging; 
use crate::fs::storage; 
use crate::arch::tsc; 
use core::arch::asm;

pub const MMAP_BASE: u64 = 0x30_0000_0000;
const MMAP_PAGES: usize = 4; // 16 KB (4 páginas de 4 KB)
const MMAP_END: u64 = MMAP_BASE + (MMAP_PAGES as u64) * 4096;
const BACKING_START_LBA: u64 = 1024; // Área dedicada fora dos metadados do TaoFS

const PTE_PRESENT: u64 = 1 << 0;
const PTE_WRITABLE: u64 = 1 << 1;
const PTE_DIRTY: u64 = 1 << 6;
const PTE_NX: u64 = 1 << 63;

static mut MMAP_PT: *mut u64 = core::ptr::null_mut();
static mut MMAP_FRAMES: [u64; MMAP_PAGES] = [0; MMAP_PAGES];
static mut MMAP_ACTIVE: bool = false;
static mut MMAP_FAULTS: usize = 0;

fn dma_read_4k(dev: &dyn storage::BlockDevice, start_lba: u64, buf_phys: u64) -> bool {
    let sec = dev.sector_size() as u64;
    let count = (4096 / sec).max(1);
    for i in 0..count {
        if dev.read_lba(start_lba + i, buf_phys + i * sec).is_err() {
            return false;
        }
    }
    true
}

fn dma_write_4k(dev: &dyn storage::BlockDevice, start_lba: u64, buf_phys: u64) -> bool {
    let sec = dev.sector_size() as u64;
    let count = (4096 / sec).max(1);
    for i in 0..count {
        if dev.write_lba(start_lba + i, buf_phys + i * sec).is_err() {
            return false;
        }
    }
    true
}

/// Tratador `#PF` sob demanda para Memory-Mapped Persistence:
/// Aloca frame, lê os 4 KB do NVMe/AHCI via DMA e mapeia na Page Table com `Dirty = 0`.
pub fn try_handle_pf(cr2: u64) -> bool {
    unsafe {
        if !*core::ptr::addr_of!(MMAP_ACTIVE) || cr2 < MMAP_BASE || cr2 >= MMAP_END {
            return false;
        }
        let pt = *core::ptr::addr_of!(MMAP_PT);
        let dev = match storage::active_device() {
            Some(d) => d,
            None => return false,
        };
        let idx = ((cr2 - MMAP_BASE) / 4096) as usize;
        let frames = &mut *core::ptr::addr_of_mut!(MMAP_FRAMES);
        if frames[idx] == 0 {
            frames[idx] = match mem::alloc_frame() {
                Some(f) => f,
                None => return false,
            };
        }
        let lba = BACKING_START_LBA + (idx as u64) * 8;
        if !dma_read_4k(dev, lba, frames[idx]) {
            return false;
        }

        // Mapeia como Present + Writable + NX (com Dirty=0; a CPU liga Dirty=1 só se houver escrita!)
        *pt.add(idx) = frames[idx] | PTE_PRESENT | PTE_WRITABLE | PTE_NX;
        asm!("invlpg [{}]", in(reg) (MMAP_BASE + (idx as u64) * 4096), options(nostack));
        *core::ptr::addr_of_mut!(MMAP_FAULTS) += 1;
        true
    }
}

/// Persiste no disco ativo apenas as páginas cujo bit hardware `Dirty` (0x40) está ligado.
pub fn sync() -> usize {
    unsafe {
        let pt = *core::ptr::addr_of!(MMAP_PT);
        let dev = match storage::active_device() {
            Some(d) => d,
            None => return 0,
        };
        let frames = *core::ptr::addr_of!(MMAP_FRAMES);
        let mut flushed = 0usize;
        for i in 0..MMAP_PAGES {
            let entry = *pt.add(i);
            if (entry & PTE_PRESENT) != 0 && (entry & PTE_DIRTY) != 0 && frames[i] != 0 {
                let lba = BACKING_START_LBA + (i as u64) * 8;
                if dma_write_4k(dev, lba, frames[i]) {
                    flushed += 1;
                    *pt.add(i) = entry & !PTE_DIRTY;
                    asm!("invlpg [{}]", in(reg) (MMAP_BASE + (i as u64) * 4096), options(nostack));
                }
            }
        }
        flushed
    }
}

pub struct MmapDemoResult {
    pub faults_load: usize,
    pub dirty_flushed: usize,
    pub total_pages: usize,
    pub sync_us: u64,
    pub verified: bool,
}

pub fn run_mmap_persistence() -> Result<MmapDemoResult, &'static str> {
    if storage::active_device().is_none() {
        return Err("Nenhum disco NVMe/AHCI ativo");
    }

    unsafe {
        if (*core::ptr::addr_of!(MMAP_PT)).is_null() {
            *core::ptr::addr_of_mut!(MMAP_PT) = paging::alloc_mmap_pt(MMAP_PAGES);
        }
        let pt = *core::ptr::addr_of!(MMAP_PT);
        let frames = &mut *core::ptr::addr_of_mut!(MMAP_FRAMES);

        // Desmapeia todas as páginas (Not-Present) para forçar carregamento sob demanda via #PF
        for i in 0..MMAP_PAGES {
            *pt.add(i) = 0;
            if frames[i] != 0 {
                mem::free_frame(frames[i]);
                frames[i] = 0;
            }
            asm!("invlpg [{}]", in(reg) (MMAP_BASE + (i as u64) * 4096), options(nostack));
        }

        *core::ptr::addr_of_mut!(MMAP_FAULTS) = 0;
        *core::ptr::addr_of_mut!(MMAP_ACTIVE) = true;

        // 1. Leitura na Página 0 -> dispara #PF #1 (DMA Read), mas Dirty permanece 0!
        let _r0 = core::ptr::read_volatile(MMAP_BASE as *const u64);

        // 2. Escrita na Página 2 -> dispara #PF #2 (DMA Read) e CPU marca hardware Dirty=1!
        let p2 = (MMAP_BASE + 2 * 4096) as *mut u64;
        core::ptr::write_volatile(p2, 0x5441_4F5F_4D4D_4150); // "TAO_MMAP"
        let faults_load = *core::ptr::addr_of!(MMAP_FAULTS);

        // 3. Sync: grava no NVMe/AHCI SOMENTE a página suja (Página 2)!
        let t0 = tsc::read_tsc();
        let dirty_flushed = sync();
        let sync_us = tsc::cycles_to_us(tsc::read_tsc().saturating_sub(t0));

        // 4. Descarta frames da RAM e relê Página 2 sob demanda via #PF para provar persistência!
        for i in 0..MMAP_PAGES {
            *pt.add(i) = 0;
            if frames[i] != 0 {
                mem::free_frame(frames[i]);
                frames[i] = 0;
            }
            asm!("invlpg [{}]", in(reg) (MMAP_BASE + (i as u64) * 4096), options(nostack));
        }
        let persisted = core::ptr::read_volatile(p2) == 0x5441_4F5F_4D4D_4150;
        *core::ptr::addr_of_mut!(MMAP_ACTIVE) = false;

        Ok(MmapDemoResult {
            faults_load,
            dirty_flushed,
            total_pages: MMAP_PAGES,
            sync_us,
            verified: persisted,
        })
    }
}
