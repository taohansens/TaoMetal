# Etapa 14 — Ring 3 Isolado + I/O Assíncrono Nativo (`TaoRing` estilo `io_uring`)

**Arquivos principais:**
- `kernel/src/paging.rs` (`map_user_sandbox` em `0x10_0000_0000` com Guard Page + NX)
- `kernel/src/uring.rs` (`TaoRing`, `metal_syscall_entry`, `user_uring_bench_start`)
- `kernel/src/main.rs` (comando `ring3`)

---

## 1. Isolamento Real de Ring 3 em `0x10_0000_0000`
Mapeamos um espaço virtual exclusivo para User-Space na marca de **64 GB (`PDPT[64]`)**, mantendo toda a RAM e código do Kernel (`0..64 GB`) como *Supervisor-Only*:
- `0x10_0000_0000`: Código User-Space (4 KB, `USER`, *Read-Only*, Executável).
- `0x10_0000_1000`: Página compartilhada **`TaoRing`** (`USER | WRITABLE | NX`).
- `0x10_0000_2000`: **Guard Page** não-mapeada (4 KB).
- `0x10_0000_3000`: Stack User-Space (`USER | WRITABLE | NX`, topo em `0x10_0000_4000`).

---

## 2. Por que `TaoRing` (estilo `io_uring`) vence o POSIX síncrono?
No modelo clássico (`read`/`write`), cada operação exige uma troca de contexto cara **Ring 3 → Ring 0 (`syscall`) → Ring 3 (`sysretq`)**.
Com o **`TaoRing`**:
- O código em Ring 3 preenche lotes de até 64 entradas diretamente na **Submission Queue (`SQ`)** em memória compartilhada.
- Com **1 única `syscall`** (`sys_uring_submit`), o Kernel processa o lote inteiro de uma vez.
- O comando **`ring3`** mede ao vivo via `RDTSC` a diferença entre **1.000 `syscall`s síncronas** vs **1.000 operações em lote no `TaoRing`**!
