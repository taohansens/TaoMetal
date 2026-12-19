# Etapa 12 — Proteção Real de Memória (`IA32_EFER.NXE` + Guard Page de 4 KB)

**Arquivos principais:**
- `kernel/src/paging.rs` (`enable_nxe`, `PAGE_NX`, divisão de 2 MB → 4 KB `PT` para `guard_page_addr`)
- `kernel/src/smp.rs` (`EFER.LME | EFER.NXE = 0x900` no trampoline `ap_pm32`)
- `kernel/src/main.rs`

---

## 1. Por que `IA32_EFER.NXE` (Bit 63 *No-Execute*) é essencial?
Sem o bit `NX`, qualquer região gravável de memória (Heap, Stack, Framebuffer) também pode ser executada pela CPU caso ocorra um *buffer overflow*.
- Habilitamos **`IA32_EFER.NXE` (bit 11)** no BSP e diretamente no trampoline dos núcleos secundários (`or eax, 0x900` em `ap_pm32`).
- Marcamos o **Kernel Heap**, a **Kernel Stack**, o **Framebuffer** e os **MMIOs** com **`PAGE_NX` (`1 << 63`)** — qualquer tentativa de executar código nessas áreas gera `#PF` imediato!

---

## 2. Guard Page de 4 KB abaixo da Kernel Stack
Em vez de deixar a Kernel Stack dentro de uma Huge Page contínua de 2 MB (onde um *stack overflow* sobrescreveria a memória vizinha em silêncio), quebramos apenas o bloco de 2 MB da stack em **512 páginas de 4 KB (`PT`)** e deixamos a página de 4 KB imediatamente abaixo da stack **não-mapeada (`0`)**. Qualquer estouro de stack dispara **`#PF`** na hora com o endereço exato em `CR2`!
