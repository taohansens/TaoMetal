# Etapa 13 — Kernel *Tickless* (One-Shot LAPIC Timer — Zero Interrupções Ociosas)

**Arquivos principais:**
- `kernel/src/apic.rs` (`init_tickless_timer`, `schedule_oneshot_timer`)
- `kernel/src/smp.rs` (`init_tickless_timer` nos núcleos secundários)
- `kernel/src/main.rs` (comando `timer`)

---

## 1. O Problema dos Timers Periódicos
Um kernel tradicional com timer periódico (ex: 1000 Hz) acorda todos os núcleos 1.000 vezes por segundo mesmo quando o sistema está 100% ocioso — gastando energia, gerando ruído de latência (*jitter*) e poluindo os caches L1/L2.

---

## 2. Kernel *Tickless* com One-Shot Timer
1. Por padrão, todos os núcleos mascaram o Timer LAPIC (`0x10000 | 0x20`) e dormem em `hlt` com **zero interrupções periódicas**.
2. Quando um evento temporal é necessário, o kernel chama **`apic::schedule_oneshot_timer(ticks)`** (modo *One-Shot* no vetor `0x20`), o núcleo dorme em `hlt` e acorda exatamente quando o contador chega a zero.
3. O comando **`timer`** no shell `TAO> ` demonstra um despertar *One-Shot* medindo o tempo exato em microssegundos via `RDTSC`!

### Resultados Observados (Impacto do Modo *Tickless* no Jitter)
- **`timer` (One-Shot `500_000` ticks)**: **`7.594 – 7.856 µs`** (0 interrupções enquanto ocioso!)
- **`alloc` (4.000 alocações em 4 núcleos)**: `Lock Global = 2.153 µs` vs **`Cache Per-CPU = 247 µs` (`8,7×` mais rápido!)**
- **`smp` (400 tarefas em 1 vs 4 núcleos)**: `1 CPU = 12.564 µs` vs **`4 CPUs = 3.378 µs` (`3,72×` speedup, quase linear!)**

