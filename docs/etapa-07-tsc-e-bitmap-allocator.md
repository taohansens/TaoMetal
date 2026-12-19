# Etapa 7 — Calibração `RDTSC` + Bitmap Frame Allocator `O(1)` + Benchmark

**Arquivos principais:**
- `kernel/src/tsc.rs` (Calibração `RDTSC` via PIT Canal 2)
- `kernel/src/mem.rs` (`BitmapFrameAllocator` com `trailing_zeros` e `free_frame`)
- `kernel/src/main.rs` (comando `bench`)

---

## 1. Medindo Tempo Real em Nanossegundos (`tsc.rs`)
No bare-metal sem Linux, o contador `RDTSC` da CPU conta ciclos de clock brutos, mas não diz quantos MHz tem o processador.
Para calibrar a frequência real:
1. Programamos o **Canal 2 do PIT** (portas `0x61`/`0x42`/`0x43`) para contar exatos **10 ms** (`11.932` ticks de `1,193182 MHz`).
2. Lemos `t0 = rdtsc()`, aguardamos o bit 5 da porta `0x61` subir e lemos `t1 = rdtsc()`.
3. `tsc_khz = (t1 - t0) / 10`. A partir daí, convertemos ciclos diretamente para **nanossegundos** e **microssegundos**!

---

## 2. Bitmap Frame Allocator `O(1)` (`mem.rs`)
Substituímos o alocador linear por um **Bitmap em `u64`** alocado dinamicamente no Heap:
- Cada bit representa uma página de **4 KB** (`1` = livre, `0` = ocupada). `206 MB` de RAM cabem em apenas **~6,5 KB** de bitmap!
- **`alloc_frame()`**: Pula palavras `0` de 64 bits de uma vez e usa a instrução de hardware **`trailing_zeros()` (`TZCNT`/`BSF`)** para encontrar o primeiro bit `1` em **1 ciclo de CPU**, mantendo `hint_word` para alocação `O(1)`.
- **`free_frame(addr)`**: Devolve a página em `O(1)` ligando o bit de volta.

O comando **`bench`** no shell `TAO> ` mede ao vivo a latência em nanossegundos por operação de `alloc_frame+free_frame` e `Box::new+drop`!

### Resultados Observados (`TSC 3915 MHz`)
- **1.000× `alloc_frame` + `free_frame` (4 KB)**: **`134 µs`** (**`134 ns/op`**)
- **1.000× `Box::new` + `drop` (Heap)**: **`254 µs`** (**`254 ns/op`**)

