# Etapa 8 — Paginação Própria (Huge Pages 2 MB) e *Write-Combining* (PAT)

**Arquivos principais:**
- `kernel/src/paging.rs` (`PML4`, `PDPT`, `PD` com Huge Pages 2 MB, `IA32_PAT`, `CR3`)
- `kernel/src/smp.rs` (`setup_pat_wc` nos núcleos secundários)
- `kernel/src/main.rs`

---

## 1. Deixando a Paginação da UEFI para Trás
Até a Etapa 7, o Kernel rodava sobre as tabelas de paginação (`CR3`) que a UEFI havia montado. Agora o **TaoOS** aloca suas próprias tabelas de páginas usando `alloc_frame()` (do nosso Bitmap Allocator):
- **1 frame** para `PML4` + **1 frame** para `PDPT` + **1 frame de `PD` por GB** (mapeando no mínimo 4 GB via **Huge Pages de 2 MB** com `CR4.PGE` *Global Pages* ativo para minimizar *TLB misses*).

---

## 2. *Write-Combining* (PAT4) no Framebuffer GOP
Em hardware real, escrever na VRAM sem *Write-Combining* força cada escrita a esperar o barramento PCIe da GPU (*Uncacheable*).
1. Na MSR **`IA32_PAT` (`0x277`)**, configuramos o slot **PAT4** (`bits 32..39`) para **`0x01` (`WC` — Write-Combining)**.
2. Nas entradas `PD` de 2 MB que cobrem o Framebuffer GOP, ligamos o bit **`PAT` de Huge Page (`bit 12 = 0x1000`)** com `PCD=0, PWT=0`, selecionando PAT4.
3. As regiões de MMIO do **LAPIC (`0xFEE00000`)** e **IOAPIC (`0xFEC00000`)** são explicitamente marcadas como **Uncacheable (`PWT | PCD`)**.
4. Como trocamos o `CR3` antes de acordar os núcleos secundários, todos os **4 núcleos** já sobem utilizando as mesmas tabelas próprias do TaoOS!

### Resultados Observados (`TSC 3921 MHz` após Paginação Própria + PAT-WC)
- **1.000× `alloc_frame` + `free_frame` (4 KB)**: **`128 µs`** (**`128 ns/op`**)
- **1.000× `Box::new` + `drop` (Heap)**: **`249 µs`** (**`249 ns/op`**)
- **Framebuffer `clear()` (4 MB / 1280×800)**: **`1.073 µs`** (**`~1,07 ms`**, vazão de ~3,7 GB/s na VRAM!)

