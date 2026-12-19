use alloc::vec;
use alloc::vec::Vec;
use linked_list_allocator::LockedHeap;
use tao_common::{BootInfo, MemoryRegion};

pub const PAGE_SIZE: u64 = 4096;
pub const KERNEL_HEAP_SIZE: u64 = 16 * 1024 * 1024; // 16 MB de Heap inicial

#[global_allocator]
static ALLOCATOR: LockedHeap = LockedHeap::empty();

/// Bitmap Frame Allocator O(1): cada bit representa 1 página física de 4 KB (1 = livre, 0 = ocupada).
/// Usa instrução de hardware `trailing_zeros` (TZCNT/BSF) para achar páginas livres em 1 ciclo.
pub struct BitmapFrameAllocator {
    bitmap: Vec<u64>,
    hint_word: usize,
    pub free_frames: u64,
    pub max_phys_addr: u64,
}

static mut FRAME_ALLOC: Option<BitmapFrameAllocator> = None;

pub struct MemoryInitSummary {
    pub heap_start: u64,
    pub heap_size: u64,
    pub total_free_frames: u64,
    pub bitmap_bytes: usize,
}

pub fn init(info: &BootInfo) -> MemoryInitSummary {
    let count = (info.region_count as usize).min(64);
    let mut regions = [MemoryRegion::default(); 64];
    let mut best_idx = 0usize;
    let mut best_len = 0u64;
    let mut max_phys = 0u64;

    for i in 0..count {
        regions[i] = info.regions[i];
        let end = regions[i].start + regions[i].len;
        if end > max_phys {
            max_phys = end;
        }
        if regions[i].len > best_len {
            best_len = regions[i].len;
            best_idx = i;
        }
    }

    // 1. Inicializa o Kernel Heap de 16 MB na maior região física livre
    let heap_start = (regions[best_idx].start + 0xFFF) & !0xFFF;
    let heap_size = KERNEL_HEAP_SIZE.min(best_len / 2);

    unsafe {
        ALLOCATOR.lock().init(heap_start as *mut u8, heap_size as usize);
    }

    let consumed = (heap_start - regions[best_idx].start) + heap_size;
    regions[best_idx].start += consumed;
    regions[best_idx].len = regions[best_idx].len.saturating_sub(consumed);

    // 2. Constrói o Bitmap no Heap (1 bit por frame de 4 KB -> ~6,5 KB para 206 MB)
    let total_possible_frames = ((max_phys + PAGE_SIZE - 1) / PAGE_SIZE) as usize;
    let num_words = (total_possible_frames + 63) / 64;
    let mut bitmap = vec![0u64; num_words];
    let mut free_frames = 0u64;

    for i in 0..count {
        let mut addr = (regions[i].start + 0xFFF) & !0xFFF;
        let end = (regions[i].start + regions[i].len) & !0xFFF;
        while addr + PAGE_SIZE <= end {
            let frame_idx = (addr / PAGE_SIZE) as usize;
            let word = frame_idx / 64;
            let bit = frame_idx % 64;
            if word < bitmap.len() {
                bitmap[word] |= 1u64 << bit;
                free_frames += 1;
            }
            addr += PAGE_SIZE;
        }
    }

    let bitmap_bytes = bitmap.len() * 8;
    unsafe {
        *core::ptr::addr_of_mut!(FRAME_ALLOC) = Some(BitmapFrameAllocator {
            bitmap,
            hint_word: 0,
            free_frames,
            max_phys_addr: max_phys,
        });
    }

    MemoryInitSummary {
        heap_start,
        heap_size,
        total_free_frames: free_frames,
        bitmap_bytes,
    }
}

/// Aloca 1 Frame físico de 4 KB em O(1) usando `trailing_zeros()` (TZCNT/BSF)
pub fn alloc_frame() -> Option<u64> {
    unsafe {
        let alloc = (&mut *core::ptr::addr_of_mut!(FRAME_ALLOC)).as_mut()?;
        let n = alloc.bitmap.len();
        for offset in 0..n {
            let idx = (alloc.hint_word + offset) % n;
            let word = alloc.bitmap[idx];
            if word != 0 {
                let bit = word.trailing_zeros() as usize;
                alloc.bitmap[idx] &= !(1u64 << bit);
                alloc.hint_word = idx;
                alloc.free_frames -= 1;
                let addr = ((idx * 64 + bit) as u64) * PAGE_SIZE;
                return Some(addr);
            }
        }
        None
    }
}

/// Libera 1 Frame físico de 4 KB em O(1) devolvendo o bit para o Bitmap
pub fn free_frame(addr: u64) {
    unsafe {
        if let Some(alloc) = (&mut *core::ptr::addr_of_mut!(FRAME_ALLOC)).as_mut() {
            if addr >= alloc.max_phys_addr || (addr & 0xFFF) != 0 {
                return;
            }
            let frame_idx = (addr / PAGE_SIZE) as usize;
            let word = frame_idx / 64;
            let bit = frame_idx % 64;
            if word < alloc.bitmap.len() && (alloc.bitmap[word] & (1u64 << bit)) == 0 {
                alloc.bitmap[word] |= 1u64 << bit;
                alloc.free_frames += 1;
                if word < alloc.hint_word {
                    alloc.hint_word = word;
                }
            }
        }
    }
}

pub fn free_frames_count() -> u64 {
    unsafe {
        (&*core::ptr::addr_of!(FRAME_ALLOC))
            .as_ref()
            .map(|a| a.free_frames)
            .unwrap_or(0)
    }
}
