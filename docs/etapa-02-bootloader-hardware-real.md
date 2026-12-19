# Etapa 2 — Bootloader Pronto para Hardware Real (`ACPI`, Stack Dedicada e Regiões Físicas)

**Arquivos principais:**
- `common/src/lib.rs` (`MemoryRegion`, `rsdp_addr`, `kernel_stack_top`)
- `bootloader/src/main.rs` (`GetInfo`, `find_acpi_rsdp`, troca de `RSP` antes do salto)
- `kernel/src/main.rs`

---

## 1. Leitura Dinâmica via `EFI_FILE_INFO_GUID`
Em placas-mãe reais, ler um arquivo grande de uma partição FAT32 com um único `read()` e buffer fixo pode truncar o kernel. Agora consultamos `GetInfo(EFI_FILE_INFO_GUID)` para obter o `file_size` exato e lemos em loop até completar 100% dos bytes do `\kernel.elf`.

## 2. Descoberta da Tabela ACPI (`RSDP`)
Antes do `ExitBootServices()`, percorremos a `ConfigurationTable` da UEFI procurando `EFI_ACPI_20_TABLE_GUID` (ou fallback ACPI 1.0). O endereço físico do **RSDP** é salvo no `BootInfo`, permitindo que o Kernel descubra futuramente os núcleos da CPU (`MADT`), o **APIC** e o controle de energia (*shutdown*).

## 3. `BootInfo` e Kernel Stack Dedicada (64 KB)
Alocamos páginas permanentes (`EfiLoaderData`) separadas para:
- **`BootInfo`** (4 KB) — nunca fica preso na stack temporária da UEFI.
- **Kernel Stack** (64 KB) — antes de saltar para `kernel_entry`, o bootloader executa `cli; mov rsp, kernel_stack_top; mov rdi, boot_info_phys; jmp kernel_entry`.

## 4. Mapa de Regiões Físicas Livres (`MemoryRegion[]`)
Extraímos cada região `EfiConventionalMemory` (`>= 1 MB`, fundindo blocos adjacentes) para que o Kernel possa inicializar um **Page Frame Allocator** físico real sem colidir com memória reservada de BIOS/MMIO/ACPI.
