# Etapa 15 — Núcleo Assimétrico Dedicado (`SQPOLL` — Zero Syscalls!)

**Arquivos principais:**
- `kernel/src/uring.rs` (`sqpoll_service_poll`, benchmark 3-vias em Ring 3)
- `kernel/src/smp.rs` (`sqpoll_service_poll` no Core 1)
- `kernel/src/main.rs` (comando `ring3`)

---

## 1. A Ideia "Fora da Caixa"
Por que todos os núcleos precisam fazer a mesma coisa? Em uma máquina multi-core, podemos dedicar um núcleo físico (**Core 1**) como **Motor de Serviços em Ring 0**:
- O Core 0 roda a aplicação em **Ring 3** preenchendo a `Submission Queue` do `TaoRing`.
- O Core 1 faz polling direto na RAM compartilhada em Ring 0 e processa os pedidos em tempo real.
- **Resultado**: A aplicação em Ring 3 executa **1.000 operações com ZERO `syscall`s** (`0` trocas de privilégio durante todo o processamento!). Quando o lote termina, `SQPOLL_ACTIVE` volta para `false` e o Core 1 volta a dormir em `hlt` (0% de CPU).

### Resultados Observados (1.000 Operações em Ring 3)
- **POSIX (`1.000 syscalls` síncronas)**: **`157 µs`**
- **`TaoRing` Batch (`16 syscalls`)**: **`149 µs`**
- **`SQPOLL` Core 1 Dedicado (`0 syscalls`)**: **`65 µs`** (**`65 ns/op` — `2,4×` mais rápido!**)

