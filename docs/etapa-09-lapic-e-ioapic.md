# Etapa 9 — Substituindo o PIC 8259 Legado por LAPIC + IOAPIC (MMIO)

**Arquivos principais:**
- `kernel/src/apic.rs` (`disable_legacy_pic`, `enable_local_apic`, `ioapic_write`, `send_eoi`)
- `kernel/src/acpi.rs` (leitura de *Interrupt Source Override* Type 2 na MADT)
- `kernel/src/keyboard.rs` (`apic::send_eoi()` via MMIO)
- `kernel/src/smp.rs` (`enable_local_apic()` nos núcleos AP)

---

## 1. Por que abandonar o PIC 8259?
O PIC 8259 vem do IBM PC de 1981: funciona via portas I/O legadas (`0x20`/`0xA0`) em barramento lento e só entrega interrupções para o núcleo 0.

Nos PCs modernos `x86_64`, as interrupções passam pelo par **IOAPIC (`0xFEC00000`) → LAPIC (`0xFEE00000`)** via **MMIO**:
1. **Desativamos o PIC 8259**: Mascaramos todas as 16 linhas (`0xFF` em `0x21` e `0xA1`).
2. **Ligamos o Local APIC (`apic.rs`)**: Configuramos `TPR = 0` e `SVR = 0x1FF` (bit 8 *Software Enable* + vetor espúrio `0xFF`) em todos os núcleos.
3. **Roteamos o Teclado (`IRQ1`) no IOAPIC**: Lemos o `irq1_gsi` da tabela ACPI MADT (tratando *Interrupt Source Overrides* Type 2) e gravamos na *Redirection Table* do IOAPIC (`0x10 + gsi*2`) apontando para o vetor `0x21` do núcleo BSP.
4. **EOI em Nanossegundos**: O `on_irq1()` agora envia `EOI` escrevendo `0` no registrador MMIO `0xB0` do LAPIC — zero portas I/O legadas!
