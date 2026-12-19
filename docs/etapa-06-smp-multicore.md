# Etapa 6 — SMP Multi-Core Real (`INIT` + `SIPI` e Trampoline 16→32→64 bits)

**Arquivos principais:**
- `kernel/src/smp.rs` (`ap_trampoline_start`, `boot_all_cores`, `ap_main`)
- `kernel/src/main.rs`

---

## 1. Por que todo núcleo secundário acorda em 16-bits?
Na arquitetura `x86_64`, ao ligar o computador apenas o **BSP (*Bootstrap Processor*)** é inicializado pela UEFI. Todos os outros núcleos (**APs — *Application Processors***) ficam dormindo no silício aguardando IPIs (*Inter-Processor Interrupts*).

Por compatibilidade histórica com a especificação Intel MP, quando um AP recebe um **`INIT` + `SIPI`**, ele **sempre acorda em 16-bits Real Mode** no endereço `vetor × 0x1000` (abaixo de 1 MB).

---

## 2. O Trampoline em `0x8000` (`smp.rs`)
1. O BSP copia o código `ap_trampoline_start..ap_trampoline_end` para o endereço físico **`0x8000`**.
2. Grava na página do trampoline (`0x8200..0x8240`) a `CR3` do BSP, a GDT temporária, o ponteiro de `ap_main` e, para cada AP, uma **Stack exclusiva** (16 KB alocados do `PhysicalFrameAllocator`).
3. Envia via **LAPIC (`0xFEE00000`, registradores `0x310` e `0x300`)**:
   - **`INIT` IPI (`0x4500`)**
   - **`SIPI` (`0x4608`, vetor `0x08` → `0x8000`)**
4. O AP acorda em `0x8000` (16 bits) → ativa **Protected Mode (32 bits)** → carrega `CR3` e `PAE/SSE` → liga `IA32_EFER.LME` e `CR0.PG` (**Long Mode 64 bits**) → troca `RSP` para sua stack exclusiva e entra em **`ap_main(apic_id)`**, incrementando `ACTIVE_CPUS` atomicamente!
