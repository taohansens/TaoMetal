#![no_std]
#![no_main]

use core::arch::asm;
use core::ffi::c_void;
use core::panic::PanicInfo;
use tao_common::{BootInfo, FramebufferInfo, MemoryRegion, MAX_MEMORY_REGIONS, TAO_BOOT_MAGIC};

type EfiStatus = usize;
type EfiHandle = *mut c_void;

#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

const EFI_LOADED_IMAGE_PROTOCOL_GUID: Guid = Guid {
    data1: 0x5B1B31A1,
    data2: 0x9562,
    data3: 0x11d2,
    data4: [0x8E, 0x3F, 0x00, 0xA0, 0xC9, 0x69, 0x72, 0x3B],
};

const EFI_SIMPLE_FILE_SYSTEM_PROTOCOL_GUID: Guid = Guid {
    data1: 0x0964e5b22,
    data2: 0x6459,
    data3: 0x11d2,
    data4: [0x8e, 0x39, 0x00, 0xa0, 0xc9, 0x69, 0x72, 0x3b],
};

const EFI_GRAPHICS_OUTPUT_PROTOCOL_GUID: Guid = Guid {
    data1: 0x9042a9de,
    data2: 0x23dc,
    data3: 0x4a38,
    data4: [0x96, 0xfb, 0x7a, 0xde, 0xd0, 0x80, 0x51, 0x6a],
};

const EFI_FILE_INFO_GUID: Guid = Guid {
    data1: 0x09576e92,
    data2: 0x6d3f,
    data3: 0x11d2,
    data4: [0x8e, 0x39, 0x00, 0xa0, 0xc9, 0x69, 0x72, 0x3b],
};

const EFI_ACPI_20_TABLE_GUID: Guid = Guid {
    data1: 0x8868e871,
    data2: 0xe4f1,
    data3: 0x11d3,
    data4: [0xbc, 0x22, 0x00, 0x80, 0xc7, 0x3c, 0x88, 0x81],
};

const EFI_ACPI_10_TABLE_GUID: Guid = Guid {
    data1: 0xeb9d2d30,
    data2: 0x2d88,
    data3: 0x11d3,
    data4: [0x9a, 0x16, 0x00, 0x90, 0x27, 0x3f, 0xc1, 0x4d],
};

#[repr(C)]
struct EfiTableHeader {
    signature: u64,
    revision: u32,
    header_size: u32,
    crc32: u32,
    reserved: u32,
}

#[repr(C)]
struct SimpleTextOutputProtocol {
    reset: usize,
    output_string: extern "efiapi" fn(*mut SimpleTextOutputProtocol, *const u16) -> EfiStatus,
}

#[repr(C)]
struct EfiConfigurationTable {
    vendor_guid: Guid,
    vendor_table: *mut c_void,
}

#[repr(C)]
struct EfiMemoryDescriptor {
    ty: u32,
    pad: u32,
    physical_start: u64,
    virtual_start: u64,
    number_of_pages: u64,
    attribute: u64,
}

#[repr(C)]
struct EfiBootServices {
    hdr: EfiTableHeader,
    raise_tpl: usize,
    restore_tpl: usize,
    allocate_pages: extern "efiapi" fn(usize, usize, usize, *mut u64) -> EfiStatus,
    free_pages: usize,
    get_memory_map: extern "efiapi" fn(*mut usize, *mut u8, *mut usize, *mut usize, *mut u32) -> EfiStatus,
    allocate_pool: extern "efiapi" fn(usize, usize, *mut *mut c_void) -> EfiStatus,
    free_pool: extern "efiapi" fn(*mut c_void) -> EfiStatus,
    create_event: usize,
    set_timer: usize,
    wait_for_event: usize,
    signal_event: usize,
    close_event: usize,
    check_event: usize,
    install_protocol_interface: usize,
    reinstall_protocol_interface: usize,
    uninstall_protocol_interface: usize,
    handle_protocol: extern "efiapi" fn(EfiHandle, *const Guid, *mut *mut c_void) -> EfiStatus,
    reserved: usize,
    register_protocol_notify: usize,
    locate_handle: usize,
    locate_device_path: usize,
    install_configuration_table: usize,
    load_image: usize,
    start_image: usize,
    exit: usize,
    unload_image: usize,
    exit_boot_services: extern "efiapi" fn(EfiHandle, usize) -> EfiStatus,
    get_next_monotonic_count: usize,
    stall: usize,
    set_watchdog_timer: extern "efiapi" fn(usize, u64, usize, *const u16) -> EfiStatus,
    connect_controller: usize,
    disconnect_controller: usize,
    open_protocol: usize,
    close_protocol: usize,
    open_protocol_information: usize,
    protocols_per_handle: usize,
    locate_handle_buffer: usize,
    locate_protocol: extern "efiapi" fn(*const Guid, *mut c_void, *mut *mut c_void) -> EfiStatus,
}

#[repr(C)]
struct EfiSystemTable {
    hdr: EfiTableHeader,
    firmware_vendor: *const u16,
    firmware_revision: u32,
    console_in_handle: EfiHandle,
    con_in: *mut c_void,
    console_out_handle: EfiHandle,
    con_out: *mut SimpleTextOutputProtocol,
    std_err_handle: EfiHandle,
    std_err: *mut SimpleTextOutputProtocol,
    runtime_services: *mut c_void,
    boot_services: *mut EfiBootServices,
    number_of_table_entries: usize,
    configuration_table: *const EfiConfigurationTable,
}

#[repr(C)]
struct EfiLoadedImageProtocol {
    revision: u32,
    parent_handle: EfiHandle,
    system_table: *mut EfiSystemTable,
    device_handle: EfiHandle,
}

#[repr(C)]
struct EfiSimpleFileSystemProtocol {
    revision: u64,
    open_volume: extern "efiapi" fn(*mut EfiSimpleFileSystemProtocol, *mut *mut EfiFileProtocol) -> EfiStatus,
}

#[repr(C)]
struct EfiFileProtocol {
    revision: u64,
    open: extern "efiapi" fn(*mut EfiFileProtocol, *mut *mut EfiFileProtocol, *const u16, u64, u64) -> EfiStatus,
    close: extern "efiapi" fn(*mut EfiFileProtocol) -> EfiStatus,
    delete: usize,
    read: extern "efiapi" fn(*mut EfiFileProtocol, *mut usize, *mut c_void) -> EfiStatus,
    write: usize,
    get_position: usize,
    set_position: usize,
    get_info: extern "efiapi" fn(*mut EfiFileProtocol, *const Guid, *mut usize, *mut c_void) -> EfiStatus,
}

#[repr(C)]
struct EfiFileInfo {
    size: u64,
    file_size: u64,
    physical_size: u64,
    create_time: [u8; 16],
    last_access_time: [u8; 16],
    modification_time: [u8; 16],
    attribute: u64,
    file_name: [u16; 64],
}

#[repr(C)]
struct EfiGraphicsOutputModeInfo {
    version: u32,
    horizontal_resolution: u32,
    vertical_resolution: u32,
    pixel_format: u32,
    pixel_bitmask: [u32; 4],
    pixels_per_scan_line: u32,
}

#[repr(C)]
struct EfiGraphicsOutputMode {
    max_mode: u32,
    mode: u32,
    info: *mut EfiGraphicsOutputModeInfo,
    size_of_info: usize,
    frame_buffer_base: u64,
    frame_buffer_size: usize,
}

#[repr(C)]
struct EfiGraphicsOutputProtocol {
    query_mode: usize,
    set_mode: usize,
    blt: usize,
    mode: *mut EfiGraphicsOutputMode,
}

#[repr(C)]
struct Elf64Ehdr {
    e_ident: [u8; 16],
    e_type: u16,
    e_machine: u16,
    e_version: u32,
    e_entry: u64,
    e_phoff: u64,
    e_shoff: u64,
    e_flags: u32,
    e_ehsize: u16,
    e_phentsize: u16,
    e_phnum: u16,
    e_shentsize: u16,
    e_shnum: u16,
    e_shstrndx: u16,
}

#[repr(C)]
struct Elf64Phdr {
    p_type: u32,
    p_flags: u32,
    p_offset: u64,
    p_vaddr: u64,
    p_paddr: u64,
    p_filesz: u64,
    p_memsz: u64,
    p_align: u64,
}

unsafe fn uefi_print(con_out: *mut SimpleTextOutputProtocol, s_utf16: &[u16]) {
    ((*con_out).output_string)(con_out, s_utf16.as_ptr());
}

macro_rules! uefi_str {
    ($s:expr) => {{
        const LEN: usize = $s.len() + 1;
        const BUF: [u16; LEN] = {
            let bytes = $s.as_bytes();
            let mut arr = [0u16; LEN];
            let mut i = 0;
            while i < bytes.len() {
                arr[i] = bytes[i] as u16;
                i += 1;
            }
            arr
        };
        &BUF
    }};
}

unsafe fn find_acpi_rsdp(st: *mut EfiSystemTable) -> u64 {
    let count = (*st).number_of_table_entries;
    let tables = (*st).configuration_table;
    if tables.is_null() {
        return 0;
    }
    let mut acpi1_addr = 0u64;
    for i in 0..count {
        let entry = &*tables.add(i);
        if entry.vendor_guid == EFI_ACPI_20_TABLE_GUID {
            return entry.vendor_table as u64;
        }
        if entry.vendor_guid == EFI_ACPI_10_TABLE_GUID {
            acpi1_addr = entry.vendor_table as u64;
        }
    }
    acpi1_addr
}

#[no_mangle]
extern "efiapi" fn efi_main(image_handle: EfiHandle, st: *mut EfiSystemTable) -> EfiStatus {
    unsafe {
        let bs = (*st).boot_services;
        let con_out = (*st).con_out;

        ((*bs).set_watchdog_timer)(0, 0, 0, core::ptr::null());
        uefi_print(con_out, uefi_str!("[TaoBoot] Bootloader UEFI v2 iniciado!\r\n"));

        // 1. Localiza GOP (Framebuffer) e ACPI RSDP
        let mut gop_ptr: *mut c_void = core::ptr::null_mut();
        let status = ((*bs).locate_protocol)(
            &EFI_GRAPHICS_OUTPUT_PROTOCOL_GUID,
            core::ptr::null_mut(),
            &mut gop_ptr,
        );
        let fb_info = if status == 0 && !gop_ptr.is_null() {
            let gop = gop_ptr as *mut EfiGraphicsOutputProtocol;
            let mode = (*gop).mode;
            let info = (*mode).info;
            uefi_print(con_out, uefi_str!("[TaoBoot] Framebuffer GOP detectado!\r\n"));
            FramebufferInfo {
                addr: (*mode).frame_buffer_base,
                size: (*mode).frame_buffer_size as u64,
                width: (*info).horizontal_resolution,
                height: (*info).vertical_resolution,
                stride: (*info).pixels_per_scan_line,
                is_bgr: (*info).pixel_format == 1,
            }
        } else {
            FramebufferInfo::default()
        };

        let rsdp_addr = find_acpi_rsdp(st);
        if rsdp_addr != 0 {
            uefi_print(con_out, uefi_str!("[TaoBoot] Tabela ACPI RSDP encontrada!\r\n"));
        }

        // 2. Abre \kernel.elf e consulta o tamanho exato via GetInfo()
        let mut loaded_img_ptr: *mut c_void = core::ptr::null_mut();
        ((*bs).handle_protocol)(image_handle, &EFI_LOADED_IMAGE_PROTOCOL_GUID, &mut loaded_img_ptr);
        let loaded_img = loaded_img_ptr as *mut EfiLoadedImageProtocol;

        let mut fs_ptr: *mut c_void = core::ptr::null_mut();
        ((*bs).handle_protocol)(
            (*loaded_img).device_handle,
            &EFI_SIMPLE_FILE_SYSTEM_PROTOCOL_GUID,
            &mut fs_ptr,
        );
        let fs = fs_ptr as *mut EfiSimpleFileSystemProtocol;

        let mut root: *mut EfiFileProtocol = core::ptr::null_mut();
        ((*fs).open_volume)(fs, &mut root);

        let mut kernel_file: *mut EfiFileProtocol = core::ptr::null_mut();
        let open_st = ((*root).open)(
            root,
            &mut kernel_file,
            uefi_str!("\\kernel.elf").as_ptr(),
            1,
            0,
        );
        if open_st != 0 {
            uefi_print(con_out, uefi_str!("[TaoBoot ERRO] \\kernel.elf nao encontrado!\r\n"));
            loop { asm!("hlt"); }
        }

        let mut file_info = core::mem::zeroed::<EfiFileInfo>();
        let mut info_size = core::mem::size_of::<EfiFileInfo>();
        ((*kernel_file).get_info)(
            kernel_file,
            &EFI_FILE_INFO_GUID,
            &mut info_size,
            &mut file_info as *mut EfiFileInfo as *mut c_void,
        );

        let elf_size = file_info.file_size as usize;
        let mut elf_buf: *mut c_void = core::ptr::null_mut();
        ((*bs).allocate_pool)(2, elf_size, &mut elf_buf);

        // Leitura em loop até completar todo o kernel.elf (seguro para qualquer tamanho)
        let mut total_read = 0usize;
        while total_read < elf_size {
            let mut chunk = elf_size - total_read;
            let st_read = ((*kernel_file).read)(
                kernel_file,
                &mut chunk,
                (elf_buf as *mut u8).add(total_read) as *mut c_void,
            );
            if st_read != 0 || chunk == 0 {
                break;
            }
            total_read += chunk;
        }
        ((*kernel_file).close)(kernel_file);
        ((*root).close)(root);
        uefi_print(con_out, uefi_str!("[TaoBoot] \\kernel.elf lido dinamicamente!\r\n"));

        // 3. Carrega segmentos ELF64 (PT_LOAD) na RAM física
        let ehdr = &*(elf_buf as *const Elf64Ehdr);
        let elf_bytes = elf_buf as *const u8;
        for i in 0..ehdr.e_phnum {
            let phoff = ehdr.e_phoff as usize + (i as usize) * (ehdr.e_phentsize as usize);
            let phdr = &*(elf_bytes.add(phoff) as *const Elf64Phdr);
            if phdr.p_type != 1 || phdr.p_memsz == 0 {
                continue;
            }
            let pages = ((phdr.p_memsz + 0xFFF) / 0x1000) as usize;
            let mut target_addr = phdr.p_paddr & !0xFFF;
            let _ = ((*bs).allocate_pages)(2, 2, pages, &mut target_addr);
            core::ptr::copy_nonoverlapping(
                elf_bytes.add(phdr.p_offset as usize),
                phdr.p_paddr as *mut u8,
                phdr.p_filesz as usize,
            );
            if phdr.p_memsz > phdr.p_filesz {
                core::ptr::write_bytes(
                    (phdr.p_paddr + phdr.p_filesz) as *mut u8,
                    0,
                    (phdr.p_memsz - phdr.p_filesz) as usize,
                );
            }
        }
        let kernel_entry = ehdr.e_entry;
        let _ = ((*bs).free_pool)(elf_buf);

        // 4. Aloca Kernel Stack dedicada (64 KB = 16 páginas) + página segura para BootInfo
        let mut stack_phys: u64 = 0;
        ((*bs).allocate_pages)(0, 2, 16, &mut stack_phys); // AllocateAnyPages, EfiLoaderData
        let kernel_stack_top = stack_phys + 16 * 4096;

        let mut boot_info_phys: u64 = 0;
        ((*bs).allocate_pages)(0, 2, 1, &mut boot_info_phys); // 4 KB para BootInfo
        let boot_info_ptr = boot_info_phys as *mut BootInfo;

        // 5. Obtém Mapa de Memória real, extrai MemoryRegions >= 1MB e chama ExitBootServices()
        let mut mmap_size: usize = 16384;
        let mut mmap_buf: *mut c_void = core::ptr::null_mut();
        ((*bs).allocate_pool)(2, mmap_size, &mut mmap_buf);

        let mut map_key: usize = 0;
        let mut desc_size: usize = 0;
        let mut desc_ver: u32 = 0;

        loop {
            let mut cur_size = mmap_size;
            let st_mmap = ((*bs).get_memory_map)(
                &mut cur_size,
                mmap_buf as *mut u8,
                &mut map_key,
                &mut desc_size,
                &mut desc_ver,
            );
            if st_mmap != 0 {
                mmap_size = cur_size + 4096;
                ((*bs).allocate_pool)(2, mmap_size, &mut mmap_buf);
                continue;
            }

            let num_entries = if desc_size > 0 { cur_size / desc_size } else { 0 };
            let mut usable_ram: u64 = 0;
            let mut regions = [MemoryRegion::default(); MAX_MEMORY_REGIONS];
            let mut region_count = 0usize;

            for idx in 0..num_entries {
                let d = &*((mmap_buf as *const u8).add(idx * desc_size) as *const EfiMemoryDescriptor);
                if d.ty == 7 {
                    let len = d.number_of_pages * 4096;
                    usable_ram += len;
                    // Ignora faixa baixa (< 1 MB) por segurança com hardware legado/EBDA
                    if d.physical_start >= 0x10_0000 {
                        if region_count > 0
                            && regions[region_count - 1].start + regions[region_count - 1].len == d.physical_start
                        {
                            regions[region_count - 1].len += len;
                        } else if region_count < MAX_MEMORY_REGIONS {
                            regions[region_count] = MemoryRegion {
                                start: d.physical_start,
                                len,
                            };
                            region_count += 1;
                        }
                    }
                }
            }

            core::ptr::write(
                boot_info_ptr,
                BootInfo {
                    magic: TAO_BOOT_MAGIC,
                    framebuffer: fb_info,
                    rsdp_addr,
                    kernel_stack_top,
                    usable_ram_bytes: usable_ram,
                    memory_map_entries: num_entries as u64,
                    region_count: region_count as u64,
                    regions,
                },
            );

            if ((*bs).exit_boot_services)(image_handle, map_key) == 0 {
                // Troca para a Kernel Stack dedicada e salta para o TaoOS!
                asm!(
                    "cli",
                    "mov rsp, {stack}",
                    "mov rdi, {info}",
                    "jmp {entry}",
                    stack = in(reg) kernel_stack_top,
                    info = in(reg) boot_info_phys,
                    entry = in(reg) kernel_entry,
                    options(noreturn)
                );
            }
        }
    }
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {
        unsafe { asm!("hlt"); }
    }
}
