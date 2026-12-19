# Etapa 5 — Otimização do Framebuffer GOP e Parser ACPI Multi-Core (`MADT`)

**Arquivos principais:**
- `kernel/src/fb.rs` (`clear` 64-bits + `draw_glyph_fast`)
- `kernel/src/acpi.rs` (`RSDP` → `XSDT`/`RSDT` → `MADT`)
- `kernel/src/main.rs` (comando `cpu`)
- `run_qemu.sh` (`-smp 4`)

---

## 1. Otimização de Performance no Framebuffer GOP (`fb.rs`)
Em hardware real, o Framebuffer de vídeo fica na memória PCIe da GPU (*MMIO / Write-Combining*). Fazer validação de limites e conversão RGB→BGR pixel por pixel torna o `clear()` lento.
- **`clear()` em 64 bits**: Agora preenche 2 pixels por escrita (`u64`) diretamente na linha da VRAM.
- **`draw_glyph_fast()`**: Valida a área do caractere uma única vez e escreve os 8×8 pixels escalados direto no ponteiro da linha, reduzindo drasticamente o tempo de renderização do console.

---

## 2. Parser ACPI Real (`acpi.rs`)
Usando o ponteiro `rsdp_addr` entregue pelo nosso Bootloader UEFI:
1. Valida a assinatura `"RSD PTR "` do **RSDP**.
2. Percorre a tabela **XSDT** (64 bits, ACPI 2.0+) ou **RSDT** (32 bits, ACPI 1.0) até encontrar a tabela **`MADT`** (`"APIC"`).
3. Lê os registros da `MADT`:
   - **Type 0 (`Processor Local APIC`)**: Lista cada núcleo de CPU habilitado na máquina e seu `APIC_ID`.
   - **Type 1 (`I/O APIC`)**: Endereço do controlador de interrupções moderno (`IOAPIC`).
   - **Type 5 (`Local APIC Address Override`)**: Endereço de 64 bits do `LAPIC` (tipicamente `0xFEE00000`).

No QEMU com `-smp 4` (ou em um PC real multi-core), o comando `cpu` no shell `TAO> ` exibe todos os núcleos físicos/lógicos detectados diretamente do firmware da placa-mãe!
