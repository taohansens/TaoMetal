# TaoMetal — Diário Técnico: Do Bootloader UEFI ao Hardware Real (`x86_64`)

Documentação passo a passo da construção do **Bootloader UEFI próprio** e do **Kernel Bare-Metal** do **TaoOS** para rodar diretamente no metal (QEMU+OVMF e PCs reais `x86_64`).

> **Leitura recomendada:** [**Arquitetura Inovadora do TaoOS — Por que Fazer Diferente dos SOs Tradicionais?**](arquitetura-inovadora.md)

## Índice das Etapas

1. **[Etapa 1 — Bootloader UEFI Próprio (`BOOTX64.EFI`), ELF64 e Framebuffer GOP](etapa-01-bootloader-uefi-e-gop.md)**
   - Como a UEFI encontra `\EFI\BOOT\BOOTX64.EFI` em FAT32.
   - Protocolos `LoadedImage`, `SimpleFileSystem` e `GOP` (*Graphics Output Protocol*).
   - `GetMemoryMap` + `ExitBootServices()` (a passagem de bastão do firmware para o seu SO) e escrita de pixels 8×8 no monitor físico.

2. **[Etapa 2 — Bootloader Pronto para Hardware Real (`ACPI`, Stack e Regiões)](etapa-02-bootloader-hardware-real.md)**
   - Leitura dinâmica do `kernel.elf` via `EFI_FILE_INFO_GUID`.
   - Descoberta da tabela **ACPI RSDP**, alocação de Kernel Stack dedicada (64 KB) + `BootInfo` permanente e extração das `MemoryRegion`s livres (`>= 1 MB`).

3. **[Etapa 3 — GDT/TSS/IDT Próprias e Memória Física (`4 KB` + Heap 16 MB)](etapa-03-gdt-idt-e-memoria-fisica.md)**
   - Substituição da GDT da UEFI (`retfq` + `ltr`), IDT 64-bits com saída visual no Framebuffer GOP.
   - `PhysicalFrameAllocator` (frames de 4 KB na RAM real) + `linked_list_allocator` (16 MB de Heap).

4. **[Etapa 4 — Scanner PCI, Teclado PS/2 (`IRQ1`) e Shell Interativo](etapa-04-pci-teclado-e-shell.md)**
   - Varredura do barramento PCI (`0xCF8`/`0xCFC`) listando GPU, NIC, Disco e Bridges.
   - PIC 8259 + `IRQ1` (porta `0x60`) e Shell `TAO> ` (`help`, `pci`, `mem`, `clear`, `reboot`) com `sti; hlt`.

5. **[Etapa 5 — Otimização GOP e Parser ACPI Multi-Core (`MADT`)](etapa-05-acpi-multicore-e-fb-rapido.md)**
   - Limpeza de tela em 64 bits e renderização rápida de glifos no Framebuffer.
   - Parsing real de `RSDP` → `XSDT`/`RSDT` → `MADT` descobrindo núcleos de CPU, `LAPIC` e `IOAPIC`.

6. **[Etapa 6 — SMP Multi-Core Real (`INIT` + `SIPI` e Trampoline 16→32→64)](etapa-06-smp-multicore.md)**
   - Acordando todos os núcleos secundários da CPU via LAPIC (`0xFEE00000`).
   - Trampoline em `0x8000`, stacks individuais por núcleo e `ap_main` em Rust 64-bits.

7. **[Etapa 7 — Calibração `RDTSC` + Bitmap Frame Allocator `O(1)`](etapa-07-tsc-e-bitmap-allocator.md)**
   - Calibração da frequência real da CPU via PIT Canal 2 para medição em nanossegundos.
   - Alocador físico por Bitmap (`trailing_zeros` + `free_frame`) e comando `bench` no shell.

8. **[Etapa 8 — Paginação Própria (Huge Pages 2 MB) e *Write-Combining* (PAT)](etapa-08-paginacao-e-pat-wc.md)**
   - Construção de `PML4`/`PDPT`/`PD` próprias cobrindo >= 4 GB, `CR4.PGE` e troca de `CR3`.
   - `IA32_PAT` (`PAT4 = WC`) no Framebuffer GOP e `Uncacheable` em LAPIC/IOAPIC.

9. **[Etapa 9 — Substituindo o PIC 8259 por LAPIC + IOAPIC (MMIO)](etapa-09-lapic-e-ioapic.md)**
   - Desativação do PIC legado, habilitação do LAPIC em todos os núcleos e roteamento de `IRQ1` no IOAPIC com EOI via MMIO.

10. **[Etapa 10 — Timer LAPIC por Núcleo e Fila Paralela Lock-Free](etapa-10-lapic-timer-e-workqueue.md)**
   - Timer periódico independente em cada núcleo (`CORE_TICKS`) e IPI `All-Excluding-Self` (`0x22`).
   - Comando `smp` comparando 1 núcleo vs 4 núcleos em paralelo com fila atômica lock-free.

11. **[Etapa 11 — Alocador Per-CPU Lock-Free (64B Cache-Line Aligned)](etapa-11-alocador-per-cpu.md)**
   - Cache local de blocos (64B/256B/1024B) por núcleo sem contenção de lock global.
   - Comando `alloc` comparando Lock Global vs Cache Per-CPU em paralelo.

12. **[Etapa 12 — Proteção Real de Memória (`NXE` + Guard Page 4 KB)](etapa-12-nxe-e-guard-pages.md)**
   - Ativação de `IA32_EFER.NXE` no BSP e APs marcando Heap, Stack e MMIO como *No-Execute*.
   - Quebra de Huge Page de 2 MB em 512 páginas de 4 KB para inserir *Guard Page* não-mapeada abaixo da Kernel Stack.

13. **[Etapa 13 — Kernel *Tickless* (One-Shot LAPIC Timer)](etapa-13-kernel-tickless.md)**
   - Fim das interrupções periódicas ociosas; núcleos dormem em `hlt` com 0 ruído.
   - Comando `timer` agendando despertar *One-Shot* no LAPIC medido via `RDTSC`.

14. **[Etapa 14 — Ring 3 Isolado + `TaoRing` Assíncrono (estilo `io_uring`)](etapa-14-ring3-e-taoring.md)**
   - Espaço User-Space isolado em `0x10_0000_0000` (Read-Only Code + Guard Page + NX Stack).
   - Comando `ring3` comparando 1.000 `syscall`s síncronas vs 1.000 operações em lote no `TaoRing`.

15. **[Etapa 15 — Núcleo Assimétrico Dedicado (`SQPOLL` Zero-Syscall)](etapa-15-nucleo-dedicado-sqpoll.md)**
   - Core 1 dedicado em Ring 0 servindo o `TaoRing` em tempo real enquanto Core 0 roda em Ring 3 com **0 syscalls**.

16. **[Etapa 16 — Telemetria de Silício (`CPUID`, PMU e L1 vs RAM)](etapa-16-telemetria-silicio-pmu.md)**
   - Identificação real da CPU, detecção de `VMX`/`AVX`/PMU, latência de L1 vs RAM e contadores de hardware (IPC, LLC Misses, Branch Misses).

17. **[Etapa 17 — SIPs em Rust (`#![forbid(unsafe_code)]`) + Posse Zero-Copy](etapa-17-sips-rust-zero-copy.md)**
   - Isolamento em tempo de compilação e transferência de posse de buffers de 1 MB sem cópia de memória (`sip`).

18. **[Etapa 18 — Hypervisor Bare-Metal Nativo (`Intel VT-x / VMX`)](etapa-18-hypervisor-vmx.md)**
   - Inicialização de `VMXON`, `VMCS` 64-bits, `VMLAUNCH` e captura de `VMExit` (`VMCALL`) direto no silício sem Linux/KVM (`vmx`).

19. **[Etapa 19 — *Watchdog* via NMI e Auto-Cura de Núcleos Travados](etapa-19-watchdog-nmi-autocura.md)**
   - Resgate de núcleo travado com `cli; loop {}` usando NMI IPI (vetor 2) e recuperação de `RIP`/`RSP` via `iretq` (`nmi`).
