use crate::arch::{acpi, entropy, pmu, security, smp, tsc, vmx};
use crate::core::{mem, sched, selftest, uring, workqueue};
use crate::drivers::{ahci, fb, keyboard, nvme, pci};
use crate::fs::{mmapfs, storage, taofs, typedfs};
use crate::net::{stack as net, tls};
use alloc::string::String;
use core::arch::asm;
use core::fmt::Write;

pub fn print_pci_devices() {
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

pub fn run(
    acpi_info: &Option<acpi::AcpiInfo>,
    cpus_online: usize,
    mem_summary: &mem::MemoryInitSummary,
    ram_mb: u64,
) -> ! {
    fb::with_console(|c| {
        c.set_fg(0x00FACC15);
        let _ = writeln!(
            c,
            "\nDIGITE 'HELP', 'PCI', 'MEM', 'CPU', 'PMU', 'VMX', 'DISK', 'FS', 'MMAP', 'TYPED', 'PING', 'DNS', 'CURL', 'HTTPS', 'RTC', 'SEC', 'TEST', 'RING3', 'INSTALL', 'RUN', 'MT', 'CLEAR', 'REBOOT'"
        );
    });
    print_prompt();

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
                                let _ = writeln!(c, "COMANDOS: HELP, PCI, MEM, CPU, PMU, VMX, DISK, FS, MMAP, TYPED, PING, DNS, CURL, HTTPS, RTC, SEC, TEST, RING3, INSTALL, RUN, MT, CLEAR, REBOOT");
                            });
                        }
                        "sec" => {
                            let s = security::audit();
                            fb::with_console(|c| {
                                c.set_fg(0x004ADE80);
                                let _ = writeln!(
                                    c,
                                    "[SECURITY] SMEP={} | SMAP={} | UMIP={} | WP={} | NXE={} | RDRAND={}",
                                    if s.smep { "ON" } else { "OFF" },
                                    if s.smap { "ON" } else { "OFF" },
                                    if s.umip { "ON" } else { "OFF" },
                                    if s.wp { "ON" } else { "OFF" },
                                    if s.nxe { "ON" } else { "OFF" },
                                    if s.rdrand { "ON" } else { "OFF" }
                                );
                            });
                        }
                        "test" => {
                            let _ = selftest::run_all();
                        }
                        "mt" => {
                            let switches = sched::run_preemptive_multitask();
                            fb::with_console(|c| {
                                c.set_fg(0x004ADE80);
                                let _ = writeln!(
                                    c,
                                    "[SCHED] MULTITAREFA PREEMPTIVA CONCLUIDA ({} TROCAS DE CONTEXTO CR3!)",
                                    switches
                                );
                            });
                        }
                        "install" => {
                            const HELLO_BIN: &[u8] = include_bytes!("../../../apps/hello_app/hello.bin");
                            const HTTPD_BIN: &[u8] = include_bytes!("../../../apps/httpd_app/httpd.bin");
                            if taofs::list().is_err() {
                                let _ = taofs::format();
                            }
                            for (name, bin) in [("hello.bin", HELLO_BIN), ("httpd.bin", HTTPD_BIN)] {
                                match taofs::put(name, bin) {
                                    Ok((gen, lba, _)) => fb::with_console(|c| {
                                        c.set_fg(0x004ADE80);
                                        let _ = writeln!(
                                            c,
                                            "[INSTALL] {} ({}B) GRAVADO NO TAOFS (GEN={}, LBA={})",
                                            name, bin.len(), gen, lba
                                        );
                                    }),
                                    Err(e) => fb::with_console(|c| {
                                        c.set_fg(0x00F87171);
                                        let _ = writeln!(c, "[INSTALL] {} ERRO: {}", name, e);
                                    }),
                                }
                            }
                        }
                        s if s == "run" || s.starts_with("run ") => {
                            let app = s.strip_prefix("run").unwrap_or("").trim();
                            let app = if app.is_empty() { "hello.bin" } else { app };
                            match taofs::get(app) {
                                Ok((bytes, lba)) => {
                                    fb::with_console(|c| {
                                        c.set_fg(0x0038BDF8);
                                        let _ = writeln!(c, "[EXEC] CARREGANDO '{}' DO TAOFS (LBA={}, {}B) -> RING 3...", app, lba, bytes.len());
                                    });
                                    match uring::run_user_code(&bytes) {
                                        Ok(uring::UserRunOutcome::Exited(code)) => fb::with_console(|c| {
                                            c.set_fg(0x004ADE80);
                                            let _ = writeln!(c, "[EXEC] '{}' ENCERROU COM EXIT_CODE={}", app, code);
                                        }),
                                        Ok(uring::UserRunOutcome::Faulted { vector, rip }) => fb::with_console(|c| {
                                            c.set_fg(0x00FACC15);
                                            let _ = writeln!(c, "[EXEC] '{}' MORTALIZADO POR FALHA #{} EM RIP=0X{:X}", app, vector, rip);
                                        }),
                                        Err(e) => fb::with_console(|c| {
                                            c.set_fg(0x00F87171);
                                            let _ = writeln!(c, "[EXEC] ERRO: {}", e);
                                        }),
                                    }
                                }
                                Err(e) => fb::with_console(|c| {
                                    c.set_fg(0x00F87171);
                                    let _ = writeln!(c, "[EXEC] ERRO LENDO '{}': {} (USE 'INSTALL')", app, e);
                                }),
                            }
                        }
                        s if s == "ring3" || s.starts_with("ring3 ") => {
                            let arg = s.strip_prefix("ring3").unwrap_or("").trim();
                            let trigger_fault = arg == "fault";
                            match uring::run_builtin_sandbox(trigger_fault) {
                                Ok(uring::UserRunOutcome::Exited(code)) => fb::with_console(|c| {
                                    c.set_fg(0x004ADE80);
                                    let _ = writeln!(c, "[KERNEL] PROCESSO RING 3 ENCERROU COM EXIT_CODE={}", code);
                                }),
                                Ok(uring::UserRunOutcome::Faulted { vector, rip }) => fb::with_console(|c| {
                                    c.set_fg(0x00FACC15);
                                    let _ = writeln!(
                                        c,
                                        "[KERNEL ISOLAMENTO] PROCESSO RING 3 MORTALIZADO POR FALHA #{} EM RIP=0X{:X} (KERNEL INTACTO!)",
                                        vector, rip
                                    );
                                }),
                                Err(e) => fb::with_console(|c| {
                                    c.set_fg(0x00F87171);
                                    let _ = writeln!(c, "[RING 3] ERRO: {}", e);
                                }),
                            }
                        }
                        "rtc" => {
                            let t = entropy::read_rtc();
                            let r = entropy::random_u64();
                            fb::with_console(|c| {
                                c.set_fg(0x004ADE80);
                                let _ = writeln!(
                                    c,
                                    "[RTC+RDRAND] DATA={:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC | RDRAND={} (0X{:016X})",
                                    t.year, t.month, t.day, t.hour, t.minute, t.second,
                                    if entropy::has_rdrand() { "HW" } else { "TSC" },
                                    r
                                );
                            });
                        }
                        s if s == "https" || s.starts_with("https ") => {
                            let host = s.strip_prefix("https").unwrap_or("").trim();
                            let host = if host.is_empty() { "google.com" } else { host };
                            fb::with_console(|c| {
                                c.set_fg(0x00FACC15);
                                let _ = writeln!(c, "[TLS 1.3] CONECTANDO A HTTPS://{}:443...", host);
                            });
                            match tls::https_get(host) {
                                Ok((ip, body, us)) => fb::with_console(|c| {
                                    c.set_fg(0x004ADE80);
                                    let _ = writeln!(
                                        c,
                                        "[HTTPS TLS 1.3] {} ({}.{}.{}.{}) -> {}B DESCRIPTOGRAFADOS EM {} US:",
                                        host, ip[0], ip[1], ip[2], ip[3], body.len(), us
                                    );
                                    c.set_fg(0x00E2E8F0);
                                    let text = core::str::from_utf8(&body).unwrap_or("<BINARIO>");
                                    for line in text.lines().take(6) {
                                        let _ = writeln!(c, "  {}", line);
                                    }
                                }),
                                Err(e) => fb::with_console(|c| {
                                    c.set_fg(0x00F87171);
                                    let _ = writeln!(c, "[TLS 1.3] ERRO: {}", e);
                                }),
                            }
                        }
                        s if s == "curl" || s.starts_with("curl ") => {
                            let host = s.strip_prefix("curl").unwrap_or("").trim();
                            let host = if host.is_empty() { "example.com" } else { host };
                            match net::http_get(host) {
                                Ok((ip, body, us)) => fb::with_console(|c| {
                                    c.set_fg(0x0038BDF8);
                                    let _ = writeln!(
                                        c,
                                        "[CURL TCP:80] {} ({}.{}.{}.{}) -> {}B EM {} US:",
                                        host, ip[0], ip[1], ip[2], ip[3], body.len(), us
                                    );
                                    c.set_fg(0x00E2E8F0);
                                    let text = core::str::from_utf8(&body).unwrap_or("<BINARIO>");
                                    for line in text.lines().take(6) {
                                        let _ = writeln!(c, "  {}", line);
                                    }
                                }),
                                Err(e) => fb::with_console(|c| {
                                    c.set_fg(0x00F87171);
                                    let _ = writeln!(c, "[CURL] ERRO: {}", e);
                                }),
                            }
                        }
                        s if s == "dns" || s.starts_with("dns ") => {
                            let host = s.strip_prefix("dns").unwrap_or("").trim();
                            let host = if host.is_empty() { "google.com" } else { host };
                            match net::resolve_dns(host) {
                                Ok((ip, us)) => fb::with_console(|c| {
                                    c.set_fg(0x004ADE80);
                                    let _ = writeln!(
                                        c,
                                        "[DNS UDP] {} -> {}.{}.{}.{} ({} US)",
                                        host, ip[0], ip[1], ip[2], ip[3], us
                                    );
                                }),
                                Err(e) => fb::with_console(|c| {
                                    c.set_fg(0x00F87171);
                                    let _ = writeln!(c, "[DNS UDP] ERRO: {}", e);
                                }),
                            }
                        }
                        "ping" => {
                            match net::ping_gateway() {
                                Ok(r) => fb::with_console(|c| {
                                    c.set_fg(0x004ADE80);
                                    let _ = writeln!(
                                        c,
                                        "[E1000 NET] PING 10.0.2.2 OK! GW_MAC={:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X} | RTT={} US | PAYLOAD={}",
                                        r.gateway_mac[0], r.gateway_mac[1], r.gateway_mac[2],
                                        r.gateway_mac[3], r.gateway_mac[4], r.gateway_mac[5],
                                        r.rtt_us,
                                        if r.payload_ok { "OK" } else { "ERR" }
                                    );
                                }),
                                Err(e) => fb::with_console(|c| {
                                    c.set_fg(0x00F87171);
                                    let _ = writeln!(c, "[E1000 NET] ERRO: {}", e);
                                }),
                            }
                        }
                        "typed" => {
                            let mut prof = match typedfs::load_typed::<typedfs::KernelProfile>("boot_profile.bin") {
                                Ok((p, _, _)) => p,
                                Err(_) => {
                                    let _ = taofs::format();
                                    let mut label = [0u8; 32];
                                    let s = b"TAOOS-ZERO-PARSE";
                                    label[..s.len()].copy_from_slice(s);
                                    typedfs::KernelProfile {
                                        boot_count: 0,
                                        cpu_mhz: tsc::mhz(),
                                        ram_mb,
                                        label,
                                    }
                                }
                            };
                            prof.boot_count += 1;
                            prof.cpu_mhz = tsc::mhz();
                            prof.ram_mb = ram_mb;

                            match typedfs::save_typed("boot_profile.bin", &prof) {
                                Ok((gen, _)) => match typedfs::load_typed::<typedfs::KernelProfile>("boot_profile.bin") {
                                    Ok((loaded, lba, load_us)) => fb::with_console(|c| {
                                        c.set_fg(0x004ADE80);
                                        let _ = writeln!(
                                            c,
                                            "[TYPED ZERO-PARSE] {} | BOOT_COUNT={} | GEN={} LBA={} | LOAD={} US",
                                            loaded.label_str(), loaded.boot_count, gen, lba, load_us
                                        );
                                    }),
                                    Err(e) => fb::with_console(|c| {
                                        c.set_fg(0x00F87171);
                                        let _ = writeln!(c, "[TYPED] ERRO LOAD: {}", e);
                                    }),
                                },
                                Err(e) => fb::with_console(|c| {
                                    c.set_fg(0x00F87171);
                                    let _ = writeln!(c, "[TYPED] ERRO SAVE: {}", e);
                                }),
                            }
                        }
                        "mmap" => {
                            match mmapfs::run_mmap_persistence() {
                                Ok(r) => fb::with_console(|c| {
                                    c.set_fg(0x0038BDF8);
                                    let _ = writeln!(
                                        c,
                                        "[MMAP PERSIST] DEMAND #PF={} | DIRTY FLUSHED={}/{} PGS",
                                        r.faults_load, r.dirty_flushed, r.total_pages
                                    );
                                    c.set_fg(0x004ADE80);
                                    let _ = writeln!(
                                        c,
                                        "[MMAP PERSIST] SYNC={} US | RELEITURA POS-EVICTION={}",
                                        r.sync_us,
                                        if r.verified { "OK (PERSISTIDO!)" } else { "ERR" }
                                    );
                                }),
                                Err(e) => fb::with_console(|c| {
                                    c.set_fg(0x00F87171);
                                    let _ = writeln!(c, "[MMAP PERSIST] ERRO: {}", e);
                                }),
                            }
                        }
                        s if s == "fs" || s.starts_with("fs ") => {
                            let arg = s.strip_prefix("fs").unwrap_or("").trim();
                            if arg == "format" {
                                match taofs::format() {
                                    Ok(gen) => fb::with_console(|c| {
                                        c.set_fg(0x004ADE80);
                                        let _ = writeln!(c, "[TAOFS] DISCO FORMATADO (COW GEN={})", gen);
                                    }),
                                    Err(e) => fb::with_console(|c| {
                                        c.set_fg(0x00F87171);
                                        let _ = writeln!(c, "[TAOFS] ERRO: {}", e);
                                    }),
                                }
                            } else if arg == "ls" {
                                match taofs::list() {
                                    Ok((gen, files)) => fb::with_console(|c| {
                                        c.set_fg(0x0038BDF8);
                                        let _ = writeln!(c, "[TAOFS] GEN={} | {} ARQUIVO(S):", gen, files.len());
                                        c.set_fg(0x00E2E8F0);
                                        for f in files {
                                            let _ = writeln!(
                                                c,
                                                "  {} ({}B, LBA={}, HASH=0X{:X})",
                                                f.name, f.size_bytes, f.data_lba, f.content_hash
                                            );
                                        }
                                    }),
                                    Err(e) => fb::with_console(|c| {
                                        c.set_fg(0x00F87171);
                                        let _ = writeln!(c, "[TAOFS] ERRO: {}", e);
                                    }),
                                }
                            } else if let Some(rest) = arg.strip_prefix("put ") {
                                let mut parts = rest.trim().splitn(2, ' ');
                                let name = parts.next().unwrap_or("");
                                let body = parts.next().unwrap_or("").trim();
                                match taofs::put(name, body.as_bytes()) {
                                    Ok((gen, lba, dedup)) => fb::with_console(|c| {
                                        c.set_fg(0x004ADE80);
                                        let _ = writeln!(
                                            c,
                                            "[TAOFS] '{}' GRAVADO (GEN={}, LBA={}{})",
                                            name,
                                            gen,
                                            lba,
                                            if dedup { ", DEDUP=SIM!" } else { "" }
                                        );
                                    }),
                                    Err(e) => fb::with_console(|c| {
                                        c.set_fg(0x00F87171);
                                        let _ = writeln!(c, "[TAOFS] ERRO: {}", e);
                                    }),
                                }
                            } else if let Some(name) = arg.strip_prefix("get ") {
                                let name = name.trim();
                                match taofs::get(name) {
                                    Ok((bytes, lba)) => fb::with_console(|c| {
                                        let text = core::str::from_utf8(&bytes).unwrap_or("<BINARIO>");
                                        c.set_fg(0x004ADE80);
                                        let _ = writeln!(c, "[TAOFS] {} (LBA={}, {}B): {}", name, lba, bytes.len(), text);
                                    }),
                                    Err(e) => fb::with_console(|c| {
                                        c.set_fg(0x00F87171);
                                        let _ = writeln!(c, "[TAOFS] ERRO: {}", e);
                                    }),
                                }
                            } else if arg == "rollback" {
                                match taofs::rollback() {
                                    Ok(gen) => fb::with_console(|c| {
                                        c.set_fg(0x004ADE80);
                                        let _ = writeln!(c, "[TAOFS] TIME-TRAVEL ROLLBACK OK -> GEN={}", gen);
                                    }),
                                    Err(e) => fb::with_console(|c| {
                                        c.set_fg(0x00F87171);
                                        let _ = writeln!(c, "[TAOFS] ERRO: {}", e);
                                    }),
                                }
                            } else {
                                fb::with_console(|c| {
                                    c.set_fg(0x00FACC15);
                                    let _ = writeln!(c, "USO: FS FORMAT | FS LS | FS PUT <NOME> <TEXTO> | FS GET <NOME> | FS ROLLBACK");
                                });
                            }
                        }
                        s if s == "disk" || s.starts_with("disk ") => {
                            let arg = s.strip_prefix("disk").unwrap_or("").trim();
                            if arg == "nvme" {
                                storage::select_device(1);
                            } else if arg == "ahci" {
                                storage::select_device(2);
                            }
                            if let Some(nv) = nvme::get_info() {
                                let cap_mb = (nv.total_sectors * (nv.sector_size as u64)) / (1024 * 1024);
                                fb::with_console(|c| {
                                    c.set_fg(0x0038BDF8);
                                    let _ = writeln!(c, "NVME: {} | SN: {} | {} MB", nv.model, nv.serial, cap_mb);
                                });
                            }
                            if let Some(ah) = ahci::get_info() {
                                let cap_mb = (ah.total_sectors * 512) / (1024 * 1024);
                                fb::with_console(|c| {
                                    c.set_fg(0x0038BDF8);
                                    let _ = writeln!(
                                        c,
                                        "AHCI: {} ({}) | {} MB",
                                        ah.model,
                                        if ah.rotational { "HDD" } else { "SSD" },
                                        cap_mb
                                    );
                                });
                            }
                            if let Some(dev) = storage::active_device() {
                                if let Some(buf) = mem::alloc_frame() {
                                    match dev.read_lba(0, buf) {
                                        Ok(()) => {
                                            let sig = unsafe { core::ptr::read_unaligned((buf + 510) as *const u16) };
                                            fb::with_console(|c| {
                                                c.set_fg(0x004ADE80);
                                                let _ = writeln!(
                                                    c,
                                                    "  ATIVO [{}]: DMA READ LBA 0 OK! SIG=0X{:04X}",
                                                    dev.name(),
                                                    sig
                                                );
                                            });
                                        }
                                        Err(st) => {
                                            fb::with_console(|c| {
                                                c.set_fg(0x00F87171);
                                                let _ = writeln!(c, "  ERRO DMA READ LBA 0: STATUS=0X{:X}", st);
                                            });
                                        }
                                    }
                                    mem::free_frame(buf);
                                }
                            } else {
                                fb::with_console(|c| {
                                    c.set_fg(0x00FACC15);
                                    let _ = writeln!(c, "[DISK] NENHUM CONTROLADOR NVME/AHCI ENCONTRADO.");
                                });
                            }
                        }
                        "vmx" => {
                            match vmx::probe_and_launch_vm() {
                                vmx::VmxStatus::NotSupported => {
                                    fb::with_console(|c| {
                                        c.set_fg(0x00FACC15);
                                        let _ = writeln!(c, "[VMX/SVM] CPU ATUAL NAO EXPOSE VT-X OU AMD-V.");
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
                        "pmu" => {
                            let r = pmu::probe_cpu_info();
                            fb::with_console(|c| {
                                c.set_fg(0x0038BDF8);
                                let _ = writeln!(c, "INFO DE SILICIO (CPUID + PMU):");
                                c.set_fg(0x00E2E8F0);
                                let _ = writeln!(c, "  CPU  : {}", r.brand);
                                let _ = writeln!(
                                    c,
                                    "  EXTS : PMU_V={} ({} CTRS) | VMX={} | AVX={}",
                                    r.pmu_version,
                                    r.gp_counters,
                                    if r.vmx_supported { "YES" } else { "NO" },
                                    if r.avx_supported { "YES" } else { "NO" }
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
                                    "HEAP: 0X{:X} ({} MB) | FRAMES 4KB LIVRES: {} | CPUS: {}",
                                    mem_summary.heap_start,
                                    mem_summary.heap_size / (1024 * 1024),
                                    mem::free_frames_count(),
                                    cpus_online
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
            unsafe { asm!("hlt"); }
        }
    }
}
