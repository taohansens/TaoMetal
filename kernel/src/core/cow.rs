#![allow(dead_code)]

use crate::core::mem;
use core::arch::asm;

const COW_VADDR_BASE: u64 = 0x20_0000_0000;
const COW_PAGES: usize = 16;
const COW_VADDR_END: u64 = COW_VADDR_BASE + (COW_PAGES as u64) * 4096;

const PTE_WRITABLE: u64 = 1 << 1;
const PTE_DIRTY: u64 = 1 << 6;

static mut COW_PT_PTR: *mut u64 = core::ptr::null_mut();
static mut COW_FRAMES: [u64; COW_PAGES] = [0; COW_PAGES];
static mut BACKUP_FRAMES: [u64; COW_PAGES] = [0; COW_PAGES];
static mut COW_ARMED: bool = false;

/// Tratador de `#PF` (Vetor 14) para Copy-on-Write em hardware:
/// Salva a página limpa em um frame de backup antes de liberar escrita e retorna `true` para `iretq`.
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

        let pte = pt.add(idx);
        *pte |= PTE_WRITABLE;
        let page_vaddr = COW_VADDR_BASE + (idx as u64) * 4096;
        asm!("invlpg [{}]", in(reg) page_vaddr, options(nostack));
        true
    }
}

/// Arma snapshot CoW marcando as páginas da região monitorada como Read-Only e limpando o bit Dirty.
pub unsafe fn arm_snapshot(pt: *mut u64, frames: [u64; COW_PAGES]) {
    *core::ptr::addr_of_mut!(COW_PT_PTR) = pt;
    *core::ptr::addr_of_mut!(COW_FRAMES) = frames;
    for i in 0..COW_PAGES {
        let entry = *pt.add(i);
        *pt.add(i) = entry & !(PTE_WRITABLE | PTE_DIRTY);
        asm!("invlpg [{}]", in(reg) (COW_VADDR_BASE + (i as u64) * 4096), options(nostack));
    }
    *core::ptr::addr_of_mut!(COW_ARMED) = true;
}

/// Reverte apenas as páginas marcadas com o bit hardware Dirty (0x40).
pub unsafe fn rollback_dirty() -> usize {
    *core::ptr::addr_of_mut!(COW_ARMED) = false;
    let pt = *core::ptr::addr_of!(COW_PT_PTR);
    if pt.is_null() {
        return 0;
    }
    let frames = *core::ptr::addr_of!(COW_FRAMES);
    let backups = &mut *core::ptr::addr_of_mut!(BACKUP_FRAMES);
    let mut restored = 0usize;

    for i in 0..COW_PAGES {
        let entry = *pt.add(i);
        if (entry & PTE_DIRTY) != 0 && backups[i] != 0 {
            restored += 1;
            core::ptr::copy_nonoverlapping(backups[i] as *const u8, frames[i] as *mut u8, 4096);
            mem::free_frame(backups[i]);
            backups[i] = 0;
            *pt.add(i) = (entry | PTE_WRITABLE) & !PTE_DIRTY;
            asm!("invlpg [{}]", in(reg) (COW_VADDR_BASE + (i as u64) * 4096), options(nostack));
        }
    }
    restored
}
