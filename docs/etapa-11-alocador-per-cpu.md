# Etapa 11 — Alocador Per-CPU Lock-Free (Fim da Contenção Multi-Core)

**Arquivos principais:**
- `kernel/src/mem.rs` (`PerCpuAllocator`, `PerCpuCache` alinhado em 64 bytes)
- `kernel/src/workqueue.rs` (`run_alloc_contention_benchmark`)
- `kernel/src/main.rs` (comando `alloc`)

---

## 1. O Problema da Contenção em Multi-Core
Quando vários núcleos alocam e liberam memória simultaneamente usando um único `LockedHeap` global:
1. Os núcleos competem pelo mesmo `Mutex` (*spinlock contention*).
2. A mesma *cache line* de 64 bytes fica saltando entre os caches L1 dos núcleos (*cache-line bouncing*).

---

## 2. A Solução: Cache Per-CPU (`tcache` / SLUB)
Em `mem.rs`, cada núcleo (`apic::current_apic_id()`) ganhou seu próprio `PerCpuCache` com **`#[repr(C, align(64))]`** para evitar *False Sharing*:
- Classes de tamanho: **64 B**, **256 B** e **1024 B** (até 64 blocos em cache local por classe).
- **`alloc` / `dealloc`**: O núcleo retira ou devolve blocos diretamente da sua própria lista encadeada local, sem tocar em nenhum *Mutex* global — apenas protegendo os 4 ciclos do ponteiro contra interrupções locais (`pushfq; cli` / `sti`).
- O comando **`alloc`** no shell compara 4.000 alocações simultâneas entre os núcleos usando **Lock Global** vs **Cache Per-CPU**!

### Resultados Observados (4.000 Alocações em 4 Núcleos)
- **Lock Global (`Mutex`)**: **`1.909 µs`** (`~477 ns/op`)
- **Cache Per-CPU (`64B` Cache-Line)**: **`367 µs`** (**`~91 ns/op` — 5,2× mais rápido!**)

