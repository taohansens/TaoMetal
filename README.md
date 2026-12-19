# TaoMetal — Bootloader UEFI Próprio + Kernel Bare-Metal (`x86_64`)

Esta pasta traz o **TaoOS** para rodar **diretamente no metal (hardware físico `x86_64`)**, com um **Bootloader UEFI escrito 100% do zero em Rust** (sem GRUB, sem Limine).

## Arquitetura

- **`common/` (`tao_common`)**: Struct `BootInfo` compartilhada entre o Bootloader e o Kernel (`FramebufferInfo` GOP + RAM livre detectada).
- **`bootloader/` (`x86_64-unknown-uefi` → `\EFI\BOOT\BOOTX64.EFI`)**:
  1. Localiza o **GOP (*Graphics Output Protocol*)** para obter o endereço do Framebuffer de vídeo.
  2. Abre `\kernel.elf` na partição FAT32 via `EFI_SIMPLE_FILE_SYSTEM_PROTOCOL`.
  3. Faz o parsing ELF64 dos segmentos `PT_LOAD`, aloca as páginas em `0x200000` (2 MB) e zera `.bss`.
  4. Obtém o mapa de memória físico real (`GetMemoryMap`), chama **`ExitBootServices()`**, desabilita interrupções (`cli`) e salta para `_start(&boot_info)`.
- **`kernel/` (`x86_64-unknown-none` → `\kernel.elf`)**:
  1. Recebe `BootInfo` em `RDI`.
  2. Desenha texto diretamente no monitor físico via **Framebuffer GOP** com fonte bitmap 8×8 própria (`src/fb.rs`) e escreve logs na serial `COM1` (`src/serial.rs`).

## Como Testar no QEMU + OVMF (WSL2 / Linux)

```bash
cd /mnt/e/TEMP/TaoOs/TaoMetal
./run_qemu.sh
```

## Como Rodar em um PC Real (`x86_64` UEFI)

O arquivo `tao_os.img` gerado pelo script é uma imagem **FAT32 UEFI bootável** completa:
- No **Windows**, grave `tao_os.img` em um pendrive usando o **Rufus** (modo DD) ou copie manualmente `\EFI\BOOT\BOOTX64.EFI` e `\kernel.elf` para um pendrive formatado em FAT32.
- No **Linux**, use `sudo dd if=tao_os.img of=/dev/sdX bs=4M status=progress && sync` (trocando `/dev/sdX` pelo seu pendrive!).
- Dê boot pelo pendrive na BIOS/UEFI do PC real!
