# Etapa 19 — *Watchdog* via NMI (Vetor 2) e Auto-Cura de Núcleos Travados

**Arquivos principais:**
- `kernel/src/apic.rs` (`send_nmi` — Delivery Mode `100` no LAPIC ICR)
- `kernel/src/idt.rs` (`isr_stub_2` e `NmiHardwareFrame`)
- `kernel/src/watchdog.rs` (`check_hang_injection`, `on_nmi`, `run_nmi_watchdog_demo`)
- `kernel/src/smp.rs` (`ap_recovery_entry`)

---

## 1. Por que a NMI vence até um `cli; loop {}`?
Quando um código trava com interrupções desabilitadas (`cli`), nenhum timer ou IRQ comum consegue interrompê-lo.
Porém, uma **NMI (*Non-Maskable Interrupt*, vetor `2`)** ignora a flag `IF` da CPU e força a entrada imediata na IDT.

## 2. Como funciona a Auto-Cura (`watchdog.rs`)
1. O comando **`nmi`** no shell injeta propositalmente um travamento `cli; loop {}` no último núcleo secundário.
2. O núcleo supervisor (BSP) envia uma **NMI IPI (`0x0000_4400`)** via LAPIC para aquele núcleo.
3. O `on_nmi()` captura o `RIP` exato onde o núcleo travou, reescreve o frame de retorno na pilha (`frame.rip = ap_recovery_entry`, `frame.rflags |= 0x200`, `frame.rsp = AP_STACK_TOP`), e o `iretq` devolve o núcleo limpo e saudável para o pool multi-core em microssegundos!

### Resultados Observados (`nmi` seguido de `smp`)
- **Resgate de Deadlock (`cli; loop {}`) no Núcleo 3**: Interceptado em `RIP=0x2046c2` e **recuperado em `35 µs`**!
- **Validação pós-cura (`smp`)**: Núcleo 3 voltou imediatamente ao pool e processou **94 tarefas** em paralelo (`C0=118, C1=94, C2=94, C3=94`, **`14.798 µs` → `3.664 µs` — `4,04×` speedup!**)

