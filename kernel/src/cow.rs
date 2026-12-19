use crate::{mem, paging, tsc};
use core::arch::asm;

const COW_VADDR_BASE: u64 = 0x20_0000_0000;
const COW_PAGES: usize = 16; // 64 KB (16 páginas de 4 KB)
const COW_VADDR_END: u64 = COW_VADDR_BASE + (COW_PAGES as u64) * 4096;

const PTE_WRITABLE: u64 = 1 << 1;
const PTE_DIRTY: u64 = 1 << 6;

static mut COW_PT_PTR: *mut u64 = core::ptr::null_mut();
static mut COW_FRAMES: [u64; COW_PAGES] = [0; COW_PAGES];
static mut BACKUP_FRAMES: [u64; COW_PAGES] = [0; COW_PAGES];
static mut COW_ARMED: bool = false;
static mut COW_FAULTS: usize = 0;

/// Tratador de #PF (Vetor 14) para Copy-on-Write:
/// Salva a página limpa em um frame de backup antes de liberar a escrita e retorna `true` para `iretq`.
pub fn try_handle_cow_pf(cr2: u64) -> bool {
    unsafe {
        if !*core::ptr::addr_of!(COW_ARMED) || cr2 < COW_VADDR_BASE || cr2 >= COW_VADDR_END {
            return false;
        }
        let pt = *core::ptr::addr_of!(COW_PT_PTR);
        if pt.is_null() {
            return false;
        }
        let idx = ((cr2 - COW_VADDR_BASE) / 4096) as usize;
        let orig_phys = (*core::ptr::addr_of!(COW_FRAMES))[idx];

        let backups = &mut *core::ptr::addr_of_mut!(BACKUP_FRAMES);
        if backups[idx] == 0 {
            let b_frame = mem::alloc_frame().expect("Sem frame para CoW Backup");
            core::ptr::copy_nonoverlapping(orig_phys as *const u8, b_frame as *mut u8, 4096);
            backups[idx] = b_frame;
        }

        // Libera escrita na PTE e invalida TLB da página
        let pte = pt.add(idx);
        *pte |= PTE_WRITABLE;
        let page_vaddr = COW_VADDR_BASE + (idx as u64) * 4096;
        asm!("invlpg [{}]", in(reg) page_vaddr, options(nostack));

        *core::ptr::addr_of_mut!(COW_FAULTS) += 1;
        true
    }
}

fn region_checksum() -> u64 {
    let mut sum = 0u64;
    let base = COW_VADDR_BASE as *const u64;
    let words = (COW_PAGES * 4096) / 8;
    for i in 0..words {
        sum = sum.wrapping_add(unsafe { core::ptr::read_volatile(base.add(i)) });
    }
    sum
}

pub struct CowResult {
    pub total_pages: usize,
    pub dirty_pages: usize,
    pub cow_faults: usize,
    pub snapshot_us: u64,
    pub rollback_us: u64,
    pub checksum_ok: bool,
}

/// Demonstra Time-Travel / Rollback Instantâneo usando bits RW + Dirty (bit 6) das Page Tables:
/// 1. Tira snapshot de 64 KB (16 páginas) marcando as PTEs como Read-Only.
/// 2. Corrompe 3 páginas (disparando #PF CoW real em hardware).
/// 3. Inspeciona o bit Dirty (0x40) e restaura apenas as 3 páginas modificadas.
pub fn run_timetravel_demo() -> CowResult {
    unsafe {
        // Garante CR0.WP (bit 16) ativo para Ring 0 respeitar páginas Read-Only!
        let mut cr0: u64;
        asm!("mov {}, cr0", out(reg) cr0, options(nomem, nostack));
        if (cr0 & (1 << 16)) == 0 {
            asm!("mov cr0, {}", in(reg) (cr0 | (1 << 16)), options(nomem, nostack));
        }

        let frames = &mut *core::ptr::addr_of_mut!(COW_FRAMES);
        if (*core::ptr::addr_of!(COW_PT_PTR)).is_null() {
            for f in frames.iter_mut() {
                *f = mem::alloc_frame().expect("Sem frame para CoW Region");
            }
            *core::ptr::addr_of_mut!(COW_PT_PTR) = paging::map_cow_region(frames);
        }

        let pt = *core::ptr::addr_of!(COW_PT_PTR);
        let backups = &mut *core::ptr::addr_of_mut!(BACKUP_FRAMES);
        for i in 0..COW_PAGES {
            if backups[i] != 0 {
                mem::free_frame(backups[i]);
                backups[i] = 0;
            }
            *pt.add(i) |= PTE_WRITABLE;
            asm!("invlpg [{}]", in(reg) (COW_VADDR_BASE + (i as u64) * 4096), options(nostack));
        }

        // 1. Preenche estado limpo (64 KB) e calcula checksum original
        let base = COW_VADDR_BASE as *mut u64;
        let words = (COW_PAGES * 4096) / 8;
        for i in 0..words {
            core::ptr::write_volatile(base.add(i), 0xAA55_0000_0000_0000u64 | (i as u64));
        }
        let clean_csum = region_checksum();

        // 2. Tira Snapshot CoW: limpa RW (bit 1) e Dirty (bit 6) em todas as 16 PTEs
        let t_snap = tsc::read_tsc();
        for i in 0..COW_PAGES {
            let entry = *pt.add(i);
            *pt.add(i) = entry & !(PTE_WRITABLE | PTE_DIRTY);
            asm!("invlpg [{}]", in(reg) (COW_VADDR_BASE + (i as u64) * 4096), options(nostack));
        }
        *core::ptr::addr_of_mut!(COW_FAULTS) = 0;
        *core::ptr::addr_of_mut!(COW_ARMED) = true;
        let snapshot_us = tsc::cycles_to_us(tsc::read_tsc().saturating_sub(t_snap));

        // 3. Simula corrupção em apenas 3 páginas (2, 7 e 13) -> dispara #PF CoW real!
        for &dirty_idx in &[2usize, 7, 13] {
            let ptr = (COW_VADDR_BASE + (dirty_idx as u64) * 4096) as *mut u64;
            core::ptr::write_volatile(ptr, 0xDEAD_BEEF_DEAD_BEEF);
            core::ptr::write_volatile(ptr.add(1), 0xBAD0_C0DE_BAD0_C0DE);
        }
        *core::ptr::addr_of_mut!(COW_ARMED) = false;

        // 4. Rollback Time-Travel: percorre os bits Dirty (bit 6) e restaura só as páginas sujas!
        let t_rb = tsc::read_tsc();
        let mut dirty_pages = 0usize;
        for i in 0..COW_PAGES {
            let entry = *pt.add(i);
            if (entry & PTE_DIRTY) != 0 && backups[i] != 0 {
                dirty_pages += 1;
                core::ptr::copy_nonoverlapping(backups[i] as *const u8, frames[i] as *mut u8, 4096);
                mem::free_frame(backups[i]);
                backups[i] = 0;
                *pt.add(i) = (entry | PTE_WRITABLE) & !PTE_DIRTY;
                asm!("invlpg [{}]", in(reg) (COW_VADDR_BASE + (i as u64) * 4096), options(nostack));
            }
        }
        let rollback_us = tsc::cycles_to_us(tsc::read_tsc().saturating_sub(t_rb));
        let restored_csum = region_checksum();

        CowResult {
            total_pages: COW_PAGES,
            dirty_pages,
            cow_faults: *core::ptr::addr_of!(COW_FAULTS),
            snapshot_us,
            rollback_us,
            checksum_ok: clean_csum == restored_csum,
        }
    }
}
