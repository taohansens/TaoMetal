#![no_std]

pub const TAO_BOOT_MAGIC: u64 = 0x5441_4F42_4F4F_5431; // "TAOBOOT1"
pub const MAX_MEMORY_REGIONS: usize = 64;

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct FramebufferInfo {
    pub addr: u64,
    pub size: u64,
    pub width: u32,
    pub height: u32,
    pub stride: u32, // PixelsPerScanLine
    pub is_bgr: bool,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct MemoryRegion {
    pub start: u64,
    pub len: u64,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct BootInfo {
    pub magic: u64,
    pub framebuffer: FramebufferInfo,
    pub rsdp_addr: u64,
    pub kernel_stack_top: u64,
    pub usable_ram_bytes: u64,
    pub memory_map_entries: u64,
    pub region_count: u64,
    pub regions: [MemoryRegion; MAX_MEMORY_REGIONS],
}
