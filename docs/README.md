# Documentação Técnica — TaoOS Metal

Índice oficial da arquitetura e da jornada de construção passo a passo do **TaoOS Metal (`x86_64`)**.

## Visão Geral e Arquitetura
- [Arquitetura do Projeto (Camadas `arch`, `core`, `drivers`, `fs`, `net`, `shell`, `apps`)](arquitetura-do-projeto.md)
- [Arquitetura Inovadora e Diferenciais do TaoOS](arquitetura-inovadora.md)

## 1. Bootloader UEFI, Core Ring 0 & Multi-Core
- [Etapa 01 — Bootloader UEFI Próprio e GOP](etapa-01-bootloader-uefi-e-gop.md)
- [Etapa 02 — Bootloader em Hardware Real](etapa-02-bootloader-hardware-real.md)
- [Etapa 03 — GDT, IDT e Memória Física](etapa-03-gdt-idt-e-memoria-fisica.md)
- [Etapa 04 — PCI, Teclado PS/2 e Shell](etapa-04-pci-teclado-e-shell.md)
- [Etapa 05 — ACPI Multi-Core e Framebuffer Rápido](etapa-05-acpi-multicore-e-fb-rapido.md)
- [Etapa 06 — SMP Multi-Core (Trampoline 16->32->64 bits)](etapa-06-smp-multicore.md)
- [Etapa 07 — Calibração TSC e Bitmap Frame Allocator O(1)](etapa-07-tsc-e-bitmap-allocator.md)
- [Etapa 08 — Paginação Própria (2MB Huge Pages) e PAT Write-Combining](etapa-08-paginacao-e-pat-wc.md)
- [Etapa 09 — Substituição do PIC por LAPIC + IOAPIC](etapa-09-lapic-e-ioapic.md)
- [Etapa 10 — LAPIC Timer e Workqueue](etapa-10-lapic-timer-e-workqueue.md)
- [Etapa 11 — Alocador Per-CPU Lock-Free (64B)](etapa-11-alocador-per-cpu.md)
- [Etapa 12 — NXE (No-Execute) e Guard Pages](etapa-12-nxe-e-guard-pages.md)
- [Etapa 13 — Kernel Tickless](etapa-13-kernel-tickless.md)

## 2. Inovações de Ring 0 & Hypervisor
- [Etapa 14 — Ring 3 e TaoRing](etapa-14-ring3-e-taoring.md)
- [Etapa 15 — Núcleo Dedicado SQPOLL (Zero-Syscall)](etapa-15-nucleo-dedicado-sqpoll.md)
- [Etapa 16 — Telemetria de Silício (CPUID + PMU)](etapa-16-telemetria-silicio-pmu.md)
- [Etapa 17 — SIPs Rust Zero-Copy](etapa-17-sips-rust-zero-copy.md)
- [Etapa 18 — Hypervisor Nativo (`AMD-V SVM` / `Intel VT-x`)](etapa-18-hypervisor-vmx.md)
- [Etapa 19 — Watchdog NMI e Auto-Cura de Núcleos](etapa-19-watchdog-nmi-autocura.md)
- [Etapa 20 — Live Kernel Hot-Patching Atômico](etapa-20-live-hotpatch.md)
- [Etapa 21 — Compute-Follows-Data (Cápsula 64B)](etapa-21-compute-follows-data.md)
- [Etapa 22 — Time-Travel / Rollback via Dirty Bits (`CoW`)](etapa-22-timetravel-cow.md)
- [Etapa 23 — Hypervisor com Nested Page Tables (`NPT`)](etapa-23-npt-hypervisor.md)
- [Etapa 24 — Adaptive Silicon Governor](etapa-24-silicon-governor.md)

## 3. Drivers de Armazenamento & TaoFS
- [Etapa 25 — Driver Nativo NVMe PCIe + DMA](etapa-25-driver-nvme.md)
- [Etapa 26 — TaoFS (Hash O(1) + CoW Ping-Pong + Deduplicação)](etapa-26-taofs-cow.md)
- [Etapa 27 — Driver Nativo SATA/AHCI (HDD & SSD)](etapa-27-driver-ahci.md)
- [Etapa 28 — Memory-Mapped Persistence (`#PF` + Dirty Bits)](etapa-28-mmap-persistence.md)
- [Etapa 29 — Typed / Zero-Parse Persistence (`SCHEMA_HASH`)](etapa-29-typed-persistence.md)

## 4. Rede Bare-Metal & TLS 1.3
- [Etapa 30 — Driver Intel `e1000` (`8086:100E`) + ARP/ICMP](etapa-30-driver-e1000.md)
- [Etapa 31 — Pilha de Rede Completa (UDP/DNS + TCP)](etapa-31-pilha-rede-completa.md)
- [Etapa 36 — `RDRAND` + `CMOS RTC` + `TCP Client` (`curl`)](etapa-36-rdrand-rtc-tcp-client.md)
- [Etapa 37 — `HTTPS / TLS 1.3` Real (`embedded-tls`)](etapa-37-https-tls13.md)

## 5. User-Space (Ring 3), Apps & Multi-Tarefa Preemptiva
- [Etapa 32 — Ring 3 Isolado, ABI de Syscalls e Contenção de Falhas](etapa-32-ring3-isolamento.md)
- [Etapa 33 — Apps Rust `no_std` Carregados do `TaoFS` (`run`)](etapa-33-apps-taofs-ring3.md)
- [Etapa 34 — Servidor HTTP Isolado em Ring 3 (`httpd.bin`)](etapa-34-httpd-ring3.md)
- [Etapa 35 — Multi-Tarefa Preemptiva em Ring 3 (`CR3` Isolado)](etapa-35-multitarefa-preemptiva.md)
