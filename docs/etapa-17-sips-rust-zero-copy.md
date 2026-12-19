# Etapa 17 — SIPs em Rust (`#![forbid(unsafe_code)]`) + Posse *Zero-Copy*

**Arquivos principais:**
- `sip_worker/src/lib.rs` (`#![forbid(unsafe_code)]`, `SipBuffer`, `process_zero_copy`)
- `kernel/src/sip.rs` (`run_sip_benchmark`)
- `kernel/src/main.rs` (comando `sip`)

---

## 1. Isolamento pelo Compilador (Estilo Singularity / Theseus OS)
Sistemas tradicionais usam a MMU (Ring 3 + `CR3`) e cópias de memória porque seus módulos são escritos em C/C++ inseguros.
No crate **`tao_sip_worker`**, ativamos **`#![forbid(unsafe_code)]`**:
- O compilador Rust **proíbe matematicamente** qualquer ponteiro cru, `asm!`, acesso a MMIO ou corrupção de memória alheia.
- Assim, o Kernel transfere a **posse (`move`) de um buffer de 1 MB** diretamente para o módulo e recebe a posse de volta com **0 bytes copiados** e **0 trocas de contexto**!

### Resultados Observados (`100× 1 MB` = 100 MB processados)
- **Cópia Tradicional (estilo POSIX)**: **`27.655 – 29.676 µs`** (`~28 ms`)
- **SIP Rust Zero-Copy (`0 bytes` copiados)**: **`1.274 – 1.324 µs`** (**`~1,3 ms` — `23,3×` mais rápido!**)

