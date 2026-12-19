#![no_std]
#![no_main]

extern crate alloc;

#[macro_use]
mod serial;
mod acpi;
mod apic;
mod cfd;
mod cow;
mod fb;
mod gdt;
mod governor;
mod hotpatch;
mod idt;
mod keyboard;
mod mem;
mod paging;
mod pci;
mod pmu;
mod sip;
mod smp;
mod tsc;
mod uring;
mod vmx;
mod watchdog;
mod workqueue;

use alloc::boxed::Box;
use alloc::string::String;
use core::arch::asm;
use core::fmt::Write;
use core::panic::PanicInfo;
use tao_common::{BootInfo, TAO_BOOT_MAGIC};

fn print_pci_devices() {
    let devs = pci::scan_bus();
    serial_println!("[TaoOS PCI] {} dispositivos encontrados:", devs.len());
    fb::with_console(|c| {
        c.set_fg(0x0038BDF8);
        let _ = writeln!(c, "\nBARRAMENTO PCI ({} DISPOSITIVOS):", devs.len());
        c.set_fg(0x00E2E8F0);
        for d in &devs {
            serial_println!(
                "  {:02x}:{:02x}.{} [{:04x}:{:04x}] {}",
                d.bus, d.dev, d.func, d.vendor_id, d.device_id, d.class_name()
            );
            let _ = writeln!(
                c,
                "  {:02X}:{:02X}.{} [{:04X}:{:04X}] {}",
                d.bus, d.dev, d.func, d.vendor_id, d.device_id, d.class_name()
            );
        }
    });
}

fn print_prompt() {
    fb::with_console(|c| {
        c.set_fg(0x004ADE80);
        let _ = write!(c, "\nTAO> ");
        c.set_fg(0x00E2E8F0);
    });
}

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

    fb::init_global(info.framebuffer);
    gdt::init(info.kernel_stack_top);
    idt::init();
    let mem_summary = mem::init(info);
    let paging_summary = paging::init(info, mem_summary.heap_start, mem_summary.heap_size);
    tsc::calibrate();

    // Faz parsing das tabelas ACPI (RSDP -> XSDT/RSDT -> MADT) para descobrir CPUs e APICs
    let acpi_info = acpi::parse(info.rsdp_addr);
    let cpu_total = acpi_info.as_ref().map(|a| a.cores.len()).unwrap_or(1);

    // Substitui o PIC 8259 legado por LAPIC + IOAPIC (MMIO direto) e ativa modo Tickless
    if let Some(ref a) = acpi_info {
        apic::init(a);
        unsafe { apic::init_tickless_timer(); }
        mem::enable_per_cpu_cache(true);
    }
    keyboard::init_ps2();

    // Acorda todos os núcleos secundários (APs) via LAPIC INIT + SIPI!
    let cpus_online = if let Some(ref a) = acpi_info {
        smp::boot_all_cores(a)
    } else {
        1
    };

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
            cpus_online,
            cpu_total,
            tsc::mhz()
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
        console.set_fg(0x00E2E8F0);
        let _ = writeln!(
            console,
            "GOP: {}X{} | RAM: {} MB",
            info.framebuffer.width, info.framebuffer.height, ram_mb
        );
    });

    print_pci_devices();

    fb::with_console(|c| {
        c.set_fg(0x00FACC15); // Amarelo
        let _ = writeln!(c, "\nDIGITE 'HELP', 'PCI', 'MEM', 'CPU', 'BENCH', 'SMP', 'TIMER', 'RING3', 'PMU', 'SIP', 'VMX', 'NMI', 'PATCH', 'CFD', 'COW', 'GOV', 'CLEAR', 'REBOOT'");
    });
    print_prompt();

    // Habilita interrupções de hardware (IRQ1 Teclado)!
    unsafe { asm!("sti"); }

    let mut cmd = String::new();
    loop {
        if let Some(ch) = keyboard::pop_char() {
            match ch {
                b'\n' => {
                    fb::with_console(|c| { let _ = writeln!(c); });
                    let trimmed = cmd.trim();
                    match trimmed {
                        "help" => {
                            fb::with_console(|c| {
                                let _ = writeln!(c, "COMANDOS: HELP, PCI, MEM, CPU, BENCH, SMP, TIMER, RING3, PMU, SIP, VMX, NMI, PATCH, CFD, COW, GOV, CLEAR, REBOOT");
                            });
                        }
                        "gov" => {
                            let c1 = governor::run_governed_workload(false);
                            let c2 = governor::run_governed_workload(true);
                            fb::with_console(|c| {
                                c.set_fg(0x004ADE80);
                                let _ = writeln!(
                                    c,
                                    "[GOVERNOR] CARGA A ({}): {} NS/OP -> {}/{} CPUS | {} US (CSUM=0X{:X})",
                                    if c1.class == governor::WorkloadClass::CpuBound { "CPU-BOUND" } else { "MEM-BOUND" },
                                    c1.sample_ns_per_op, c1.chosen_cores, c1.total_cores, c1.exec_us, c1.checksum
                                );
                                c.set_fg(0x0038BDF8);
                                let _ = writeln!(
                                    c,
                                    "[GOVERNOR] CARGA B ({}): {} NS/OP -> {}/{} CPUS | {} US (CSUM=0X{:X})",
                                    if c2.class == governor::WorkloadClass::CpuBound { "CPU-BOUND" } else { "MEM-BOUND" },
                                    c2.sample_ns_per_op, c2.chosen_cores, c2.total_cores, c2.exec_us, c2.checksum
                                );
                            });
                        }
                        "cow" => {
                            let r = cow::run_timetravel_demo();
                            fb::with_console(|c| {
                                c.set_fg(0x0038BDF8);
                                let _ = writeln!(
                                    c,
                                    "[TIMETRAVEL COW] SNAPSHOT={} US | #PF COW={} | DIRTY={}/{} PGS",
                                    r.snapshot_us, r.cow_faults, r.dirty_pages, r.total_pages
                                );
                                c.set_fg(0x004ADE80);
                                let _ = writeln!(
                                    c,
                                    "[TIMETRAVEL COW] ROLLBACK={} US (APENAS SUJAS) | CHECKSUM={}",
                                    r.rollback_us,
                                    if r.checksum_ok { "OK" } else { "ERR" }
                                );
                            });
                        }
                        "cfd" => {
                            let r = cfd::run_compute_follows_data();
                            fb::with_console(|c| {
                                c.set_fg(0x004ADE80);
                                let _ = writeln!(
                                    c,
                                    "[CFD] CAPSULA {}B -> CORE {} ({} KB EM L2 QUENTE): {} US (CSUM=0X{:X})",
                                    r.capsule_bytes, r.owner_apic, r.data_kb, r.dispatch_us, r.checksum
                                );
                            });
                        }
                        "patch" => {
                            let r = hotpatch::apply_live_hotpatch();
                            fb::with_console(|c| {
                                c.set_fg(0x0038BDF8);
                                let _ = writeln!(
                                    c,
                                    "[HOTPATCH] STUB=0X{:X} -> V{}=0X{:X} ({} APS PAUSADOS)",
                                    r.stub_addr,
                                    if r.target_v2 { 2 } else { 1 },
                                    r.target_addr,
                                    r.paused_aps
                                );
                                c.set_fg(0x004ADE80);
                                let _ = writeln!(
                                    c,
                                    "[HOTPATCH] ANTES F(42)={} -> DEPOIS F(42)={} | DOWNTIME: {} NS ({} US)",
                                    r.before_val,
                                    r.after_val,
                                    r.downtime_ns,
                                    r.downtime_ns / 1000
                                );
                            });
                        }
                        "nmi" => {
                            let target = acpi_info
                                .as_ref()
                                .and_then(|a| a.cores.last().map(|c| c.apic_id as usize))
                                .unwrap_or(0);
                            if target == apic::current_apic_id() || cpus_online <= 1 {
                                fb::with_console(|c| {
                                    c.set_fg(0x00FACC15);
                                    let _ = writeln!(c, "[NMI] PRECISA DE >= 2 NUCLEOS ATIVOS PARA RESGATAR AP.");
                                });
                            } else {
                                fb::with_console(|c| {
                                    c.set_fg(0x00F87171);
                                    let _ = writeln!(c, "[WATCHDOG] TRAVANDO NUCLEO {} COM CLI + LOOP INFINITO...", target);
                                });
                                let r = watchdog::run_nmi_watchdog_demo(target);
                                fb::with_console(|c| {
                                    if r.healed {
                                        c.set_fg(0x004ADE80);
                                        let _ = writeln!(
                                            c,
                                            "[NMI AUTO-CURA] NUCLEO {} RESGATADO DE RIP=0X{:X} EM {} US!",
                                            r.target_apic, r.hang_rip, r.heal_us
                                        );
                                    } else {
                                        c.set_fg(0x00F87171);
                                        let _ = writeln!(c, "[NMI] TIMEOUT AO AGUARDAR RECUPERACAO.");
                                    }
                                });
                            }
                        }
                        "vmx" => {
                            match vmx::probe_and_launch_vm() {
                                vmx::VmxStatus::NotSupported => {
                                    fb::with_console(|c| {
                                        c.set_fg(0x00FACC15);
                                        let _ = writeln!(c, "[VMX/SVM] CPU ATUAL NAO EXPOSE VT-X OU AMD-V.");
                                        let _ = writeln!(c, "          RODE DIRETO NO PENDRIVE (RYZEN/INTEL REAL)!");
                                    });
                                }
                                vmx::VmxStatus::BiosLocked => {
                                    fb::with_console(|c| {
                                        c.set_fg(0x00F87171);
                                        let _ = writeln!(c, "[VMX/SVM] VIRTUALIZACAO DESABILITADA NA BIOS/UEFI.");
                                    });
                                }
                                vmx::VmxStatus::Launched { vendor, exit_reason, npt_verified } => {
                                    fb::with_console(|c| {
                                        c.set_fg(0x004ADE80);
                                        let _ = writeln!(
                                            c,
                                            "[{}] VMLAUNCH/VMRUN OK! EXIT=0X{:X} | NPT={}",
                                            vendor,
                                            exit_reason,
                                            if npt_verified { "OK (2-LEVEL ISOLADO)" } else { "OFF" }
                                        );
                                    });
                                }
                            }
                        }
                        "sip" => {
                            let r = sip::run_sip_zero_copy();
                            fb::with_console(|c| {
                                c.set_fg(0x004ADE80);
                                let _ = writeln!(
                                    c,
                                    "SIP RUST ZERO-COPY (100X 1MB, 0B COPIADOS): {} US (CSUM=0X{:X})",
                                    r.zero_copy_us, r.checksum
                                );
                            });
                        }
                        "pmu" => {
                            let r = pmu::run_telemetry_probe();
                            fb::with_console(|c| {
                                c.set_fg(0x0038BDF8);
                                let _ = writeln!(c, "TELEMETRIA DE SILICIO (PMU + CPUID):");
                                c.set_fg(0x00E2E8F0);
                                let _ = writeln!(c, "  CPU    : {}", r.brand);
                                let _ = writeln!(
                                    c,
                                    "  EXTS   : PMU_V={} ({} CTRS) | VMX={} | AVX={}",
                                    r.pmu_version,
                                    r.gp_counters,
                                    if r.vmx_supported { "YES" } else { "NO" },
                                    if r.avx_supported { "YES" } else { "NO" }
                                );
                                c.set_fg(0x004ADE80);
                                let _ = writeln!(
                                    c,
                                    "  L1 HIT : {}.{} NS | RAM/LLC STRIDE: {}.{} NS",
                                    r.l1_hit_ns_x10 / 10,
                                    r.l1_hit_ns_x10 % 10,
                                    r.ram_miss_ns_x10 / 10,
                                    r.ram_miss_ns_x10 % 10
                                );
                                if r.pmu_version >= 2 && r.hw_cycles > 0 {
                                    let ipc_x100 = (r.hw_instructions * 100) / r.hw_cycles;
                                    let _ = writeln!(
                                        c,
                                        "  HW PMU : INST={} CYC={} IPC={}.{:02} LLC_MISS={} BR_MISS={}",
                                        r.hw_instructions,
                                        r.hw_cycles,
                                        ipc_x100 / 100,
                                        ipc_x100 % 100,
                                        r.hw_llc_misses,
                                        r.hw_branch_misses
                                    );
                                }
                            });
                        }
                        "ring3" => {
                            let r = uring::run_ring3_sqpoll();
                            fb::with_console(|c| {
                                c.set_fg(0x004ADE80);
                                let _ = writeln!(
                                    c,
                                    "RING 3 TAORING SQPOLL (1000 OPS, 0 SYSCALL): {} US (CSUM=0X{:X})",
                                    r.sqpoll_us, r.cq_sum
                                );
                            });
                        }
                        "timer" => {
                            let before = workqueue::get_core_ticks(apic::current_apic_id());
                            let t0 = tsc::read_tsc();
                            unsafe { apic::schedule_oneshot_timer(500_000); }
                            while workqueue::get_core_ticks(apic::current_apic_id()) == before {
                                unsafe { asm!("hlt"); }
                            }
                            let elapsed_us = tsc::cycles_to_us(tsc::read_tsc().saturating_sub(t0));
                            unsafe { apic::init_tickless_timer(); }
                            fb::with_console(|c| {
                                c.set_fg(0x004ADE80);
                                let _ = writeln!(
                                    c,
                                    "ONE-SHOT LAPIC TIMER ACORDOU O NUCLEO EM {} US (ZERO TICKS OCIO!)",
                                    elapsed_us
                                );
                            });
                        }
                        "smp" => {
                            let r = workqueue::run_parallel_work(400);
                            fb::with_console(|c| {
                                c.set_fg(0x004ADE80);
                                let _ = writeln!(
                                    c,
                                    "SMP MULTI-CORE ({} CPUS, 400 TAREFAS): {} US (CSUM=0X{:X})",
                                    cpus_online, r.multi_core_us, r.checksum
                                );
                                c.set_fg(0x00E2E8F0);
                                let _ = write!(c, "  TAREFAS POR NUCLEO:");
                                if let Some(ref a) = acpi_info {
                                    for core in &a.cores {
                                        let id = core.apic_id as usize;
                                        if id < r.per_core.len() {
                                            let _ = write!(c, " C{}={}", id, r.per_core[id]);
                                        }
                                    }
                                } else {
                                    let _ = write!(c, " C0={}", r.per_core[0]);
                                }
                                let _ = writeln!(c);
                            });
                        }
                        "bench" => {
                            let t0 = tsc::read_tsc();
                            for _ in 0..1000 {
                                if let Some(f) = mem::alloc_frame() {
                                    mem::free_frame(f);
                                }
                            }
                            let t_frame = tsc::read_tsc().saturating_sub(t0);

                            let t1 = tsc::read_tsc();
                            for i in 0..1000u64 {
                                let b = Box::new(i);
                                core::hint::black_box(&*b);
                            }
                            let t_heap = tsc::read_tsc().saturating_sub(t1);

                            let t2 = tsc::read_tsc();
                            fb::with_console(|c| c.clear());
                            let t_fb = tsc::read_tsc().saturating_sub(t2);

                            fb::with_console(|c| {
                                c.set_fg(0x0038BDF8);
                                let _ = writeln!(c, "BENCHMARK HARDWARE (TSC {} MHZ):", tsc::mhz());
                                c.set_fg(0x00E2E8F0);
                                let _ = writeln!(
                                    c,
                                    "  1000X FRAME ALLOC+FREE : {} US ({} NS/OP)",
                                    tsc::cycles_to_us(t_frame),
                                    tsc::cycles_to_ns(t_frame) / 1000
                                );
                                let _ = writeln!(
                                    c,
                                    "  1000X HEAP BOX ALLOC+FREE: {} US ({} NS/OP)",
                                    tsc::cycles_to_us(t_heap),
                                    tsc::cycles_to_ns(t_heap) / 1000
                                );
                                let _ = writeln!(
                                    c,
                                    "  FRAMEBUFFER CLEAR (4MB)  : {} US",
                                    tsc::cycles_to_us(t_fb)
                                );
                            });
                        }
                        "pci" => print_pci_devices(),
                        "cpu" => {
                            fb::with_console(|c| {
                                if let Some(ref a) = acpi_info {
                                    c.set_fg(0x0038BDF8);
                                    let _ = writeln!(
                                        c,
                                        "ACPI REV {} | LAPIC: 0X{:X} | ATIVOS: {}",
                                        a.revision, a.local_apic_addr, smp::active_cpus()
                                    );
                                    c.set_fg(0x00E2E8F0);
                                    for core in &a.cores {
                                        let _ = writeln!(
                                            c,
                                            "  CPU PROC_ID={} APIC_ID={} TICKS={}",
                                            core.processor_id,
                                            core.apic_id,
                                            workqueue::get_core_ticks(core.apic_id as usize)
                                        );
                                    }
                                } else {
                                    let _ = writeln!(c, "ACPI MADT NAO ENCONTRADA");
                                }
                            });
                        }
                        "mem" => {
                            fb::with_console(|c| {
                                let _ = writeln!(
                                    c,
                                    "HEAP: 0X{:X} ({} MB) | FRAMES 4KB LIVRES: {}",
                                    mem_summary.heap_start,
                                    mem_summary.heap_size / (1024 * 1024),
                                    mem::free_frames_count()
                                );
                            });
                        }
                        "clear" => fb::with_console(|c| c.clear()),
                        "reboot" => keyboard::reboot_system(),
                        "" => {}
                        _ => {
                            fb::with_console(|c| {
                                c.set_fg(0x00F87171);
                                let _ = writeln!(c, "COMANDO DESCONHECIDO: {}", trimmed);
                            });
                        }
                    }
                    cmd.clear();
                    print_prompt();
                }
                0x08 => {
                    if !cmd.is_empty() {
                        cmd.pop();
                        fb::with_console(|c| c.write_char(0x08));
                    }
                }
                byte => {
                    if cmd.len() < 60 {
                        cmd.push(byte as char);
                        fb::with_console(|c| c.write_char(byte));
                    }
                }
            }
        } else {
            // Dorme em 0% de CPU até a próxima interrupção de teclado!
            unsafe { asm!("hlt"); }
        }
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
