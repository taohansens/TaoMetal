#![no_std]
#![no_main]
#![cfg_attr(feature = "ci-autotest", allow(dead_code))]

extern crate alloc;

#[macro_use]
mod drivers;
mod arch;
mod core;
mod fs;
mod net;
mod shell;

use ::core::arch::asm;
use ::core::fmt::Write;
use ::core::panic::PanicInfo;
use tao_common::{BootInfo, TAO_BOOT_MAGIC};

use crate::arch::{acpi, apic, gdt, idt, paging, security, smp, tsc};
use crate::core::{mem, selftest, uring};
use crate::drivers::{ahci, e1000, fb, keyboard, nvme};

#[no_mangle]
#[link_section = ".text.boot"]
pub extern "C" fn _start(boot_info_ptr: *const BootInfo) -> ! {
    serial_println!("\n[TaoOS Metal] Kernel 64-bits assumiu o controle do hardware!");

    if boot_info_ptr.is_null() {
        loop { unsafe { asm!("hlt"); } }
    }
    let info = unsafe { &*boot_info_ptr };
    if info.magic != TAO_BOOT_MAGIC {
        loop { unsafe { asm!("hlt"); } }
    }

    // 1. Subsistema gráfico, CPU (GDT/TSS/IDT), Memória e Paginação
    fb::init_global(info.framebuffer);
    gdt::init(info.kernel_stack_top);
    idt::init();
    let mem_summary = mem::init(info);
    let paging_summary = paging::init(info, mem_summary.heap_start, mem_summary.heap_size);
    tsc::calibrate();
    let sec_report = security::init();
    uring::init_syscalls();

    // 2. ACPI, LAPIC+IOAPIC Tickless e SMP Multi-Core
    let acpi_info = acpi::parse(info.rsdp_addr);
    let cpu_total = acpi_info.as_ref().map(|a| a.cores.len()).unwrap_or(1);

    if let Some(ref a) = acpi_info {
        apic::init(a);
        unsafe { apic::init_tickless_timer(); }
        mem::enable_per_cpu_cache(true);
    }
    keyboard::init_ps2();

    let cpus_online = if let Some(ref a) = acpi_info {
        smp::boot_all_cores(a)
    } else {
        1
    };

    // 3. Drivers PCIe (NVMe, SATA AHCI, Intel e1000)
    let nvme_info = nvme::init();
    let ahci_info = ahci::init();
    let nic_mac = e1000::init();

    // 4. Banner de Boot
    let ram_mb = info.usable_ram_bytes / (1024 * 1024);
    fb::with_console(|console| {
        console.set_fg(0x0038BDF8);
        let _ = writeln!(console, "==========================================");
        let _ = writeln!(console, "   TAOOS BARE-METAL X86_64 (RING 0)       ");
        let _ = writeln!(console, "==========================================");

        console.set_fg(0x004ADE80);
        let _ = writeln!(
            console,
            "[OK] GDT/IDT/HEAP({}MB)/BITMAP({}B, {} FRAMES)",
            mem_summary.heap_size / (1024 * 1024),
            mem_summary.bitmap_bytes,
            mem_summary.total_free_frames
        );
        let _ = writeln!(
            console,
            "[OK] SMP MULTI-CORE: {}/{} NUCLEOS | CPU: {} MHZ",
            cpus_online, cpu_total, tsc::mhz()
        );
        let _ = writeln!(
            console,
            "[OK] PAGINACAO PROPRIA (CR3=0X{:X}, {}GB, PAT-WC={}, NXE={})",
            paging_summary.pml4_phys,
            paging_summary.mapped_gb,
            if paging_summary.wc_enabled { "ON" } else { "OFF" },
            if paging_summary.nxe_enabled { "ON" } else { "OFF" }
        );
        let _ = writeln!(
            console,
            "[OK] LAPIC+IOAPIC (TICKLESS) | GUARD PAGE: 0X{:X}",
            paging_summary.guard_page_addr
        );
        let _ = writeln!(
            console,
            "[OK] ENGINES: HOTPATCH, CFD, COW-#PF, SQPOLL, NMI-HEAL, GOVERNOR"
        );
        let _ = writeln!(
            console,
            "[OK] SECURITY: SMEP={} SMAP={} UMIP={} WP={} NXE={}",
            if sec_report.smep { "ON" } else { "OFF" },
            if sec_report.smap { "ON" } else { "OFF" },
            if sec_report.umip { "ON" } else { "OFF" },
            if sec_report.wp { "ON" } else { "OFF" },
            if sec_report.nxe { "ON" } else { "OFF" }
        );
        if let Some(nv) = nvme_info {
            let cap_mb = (nv.total_sectors * (nv.sector_size as u64)) / (1024 * 1024);
            let _ = writeln!(console, "[OK] NVME SSD: {} ({} MB, {}B/SETOR)", nv.model, cap_mb, nv.sector_size);
        }
        if let Some(ah) = ahci_info {
            let cap_mb = (ah.total_sectors * 512) / (1024 * 1024);
            let _ = writeln!(
                console,
                "[OK] SATA AHCI: {} ({}, {} MB)",
                ah.model,
                if ah.rotational { "HDD" } else { "SSD" },
                cap_mb
            );
        }
        if let Some(mac) = nic_mac {
            let _ = writeln!(
                console,
                "[OK] INTEL E1000 NIC: MAC {:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
                mac[0], mac[1], mac[2], mac[3], mac[4], mac[5]
            );
        }
        console.set_fg(0x00E2E8F0);
        let _ = writeln!(console, "GOP: {}X{} | RAM: {} MB", info.framebuffer.width, info.framebuffer.height, ram_mb);
    });

    #[cfg(feature = "ci-autotest")]
    {
        unsafe { asm!("sti"); }
        let res = selftest::run_all();
        let code: u8 = if res.passed == res.total { 0x10 } else { 0x11 };
        unsafe {
            asm!("out dx, al", in("dx") 0xF4u16, in("al") code, options(nomem, nostack));
        }
        loop { unsafe { asm!("hlt"); } }
    }

    #[cfg(not(feature = "ci-autotest"))]
    {
        let _ = &selftest::run_all;
        shell::print_pci_devices();
        shell::run(&acpi_info, cpus_online, &mem_summary, ram_mb);
    }
}

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    serial_println!("[TaoOS Metal PANIC] {}", info);
    fb::with_console(|c| {
        c.set_fg(0x00F87171);
        let _ = writeln!(c, "\n[PANIC] {}", info);
    });
    loop {
        unsafe { asm!("hlt"); }
    }
}
