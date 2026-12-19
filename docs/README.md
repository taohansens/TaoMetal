# TaoMetal — Diário Técnico: Do Bootloader UEFI ao Hardware Real (`x86_64`)

Documentação passo a passo da construção do **Bootloader UEFI próprio** e do **Kernel Bare-Metal** do **TaoOS** para rodar diretamente no metal (QEMU+OVMF e PCs reais `x86_64`).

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
