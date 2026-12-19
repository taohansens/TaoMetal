# Etapa 1 — Bootloader UEFI Próprio (`BOOTX64.EFI`), ELF64 e Framebuffer GOP

**Arquivos principais:**
- `common/src/lib.rs` (`BootInfo`, `FramebufferInfo`)
- `bootloader/src/main.rs` (`efi_main`)
- `kernel/src/fb.rs` e `kernel/src/main.rs`
- `run_qemu.sh` (Geração de imagem FAT32 `tao_os.img` + QEMU/OVMF)

---

## 1. Como um PC `x86_64` moderno boota (UEFI vs BIOS Legacy)

Ao ligar um computador moderno, o firmware **UEFI**:
1. Inicializa a placa-mãe, RAM e vídeo.
2. Já coloca o processador em **Long Mode 64-bits** com **Identity Mapping** de toda a RAM física.
3. Procura partições **FAT32** contendo o executável PE32+ no caminho padrão `\EFI\BOOT\BOOTX64.EFI`.
4. Executa `efi_main(image_handle, system_table)` usando a convenção de chamada **`extern "efiapi"`** (Microsoft x64 ABI).

---

## 2. O que o nosso Bootloader faz passo a passo (`bootloader/src/main.rs`)

1. **Desativa o Watchdog Timer (`SetWatchdogTimer(0)`)**: Por padrão, a UEFI reinicia o PC após 5 minutos se o bootloader não entregar o controle.
2. **Captura o Framebuffer de Vídeo (`GOP`)**: Consulta o `EFI_GRAPHICS_OUTPUT_PROTOCOL` para descobrir o endereço físico da memória de vídeo (`frame_buffer_base`), resolução (`width × height`), `stride` (*PixelsPerScanLine*) e formato de pixel (`RGB` ou `BGR`).
3. **Lê `\kernel.elf` do disco FAT32**: Usa `LoadedImageProtocol` → `DeviceHandle` → `SimpleFileSystemProtocol` → `OpenVolume()` → `Open("\\kernel.elf")`.
4. **Carrega os segmentos ELF64 (`PT_LOAD`)**: Aloca páginas físicas exatas via `BootServices->AllocatePages(AllocateAddress)` em `0x200000` (2 MB), copia `.text`/`.rodata`/`.data` e zera `.bss`.
5. **Obtém o Mapa de Memória e chama `ExitBootServices()`**:
   - `GetMemoryMap()` retorna todas as regiões da RAM física e uma `map_key`.
   - `ExitBootServices(image_handle, map_key)` encerra o firmware UEFI definitivamente. A partir dessa linha, **não existem mais serviços da UEFI** — o TaoOS é o dono absoluto do hardware!
6. **Salta para o Kernel**: Executa `cli` e chama `_start(&boot_info)` no endereço `e_entry` do kernel.

---

## 3. Desenhando na Tela sem Driver de Placa de Vídeo (`kernel/src/fb.rs`)

Após o `ExitBootServices()`, o Framebuffer GOP continua mapeado na RAM física. Escrever um pixel `0x00RRGGBB` na posição `(x, y)` resume-se a gravar um `u32` em:
```text
endereço = fb.addr + (y * fb.stride + x) * 4
```
Usando nossa fonte bitmap 8×8, o Kernel renderiza texto nítido diretamente no monitor físico sem precisar de nenhum driver da Intel/AMD/NVIDIA.
