# Etapa 3 — GDT/TSS/IDT Próprias e Gerenciador de Memória Física (`4 KB` + Heap)

**Arquivos principais:**
- `kernel/src/gdt.rs` (`GDT` + `TSS` + `retfq` + `ltr`)
- `kernel/src/idt.rs` (256 vetores + captura de `#DE`, `#UD`, `#DF`, `#GP`, `#PF` no GOP e `COM1`)
- `kernel/src/mem.rs` (`PhysicalFrameAllocator` de 4 KB + `linked_list_allocator` de 16 MB)
- `kernel/src/fb.rs` (`GLOBAL_CONSOLE`)

---

## 1. Por que substituir a GDT e a IDT da UEFI?
Após o `ExitBootServices()`, a CPU ainda está usando a GDT temporária que o firmware UEFI deixou na memória. Assim que o Kernel começa a gerenciar a RAM física livre, ele precisa ser dono das suas próprias tabelas:
- **`gdt::init(kernel_stack_top)`**: Carrega uma GDT de 7 entradas (Kernel Code/Data, User Code/Data e TSS de 16 bytes), recarrega o registrador `CS` usando um *far return* (`push 0x08; lea rax, ...; push rax; retfq`), atualiza `DS/ES/FS/GS/SS` e carrega o **TSS** (`ltr 0x28`) com `rsp0 = kernel_stack_top`.
- **`idt::init()`**: Registra 256 vetores com stubs `global_asm!` para capturar exceções de CPU (`#DE`, `#UD`, `#DF`, `#GP`, `#PF` com leitura de `CR2`) e imprimir o erro **direto na tela do monitor físico (GOP)** além da serial `COM1`.

---

## 2. Alocador de Frames Físicos (`4 KB`) + Heap Real (`16 MB`)
Em `mem::init(info)`:
1. Percorremos as `MemoryRegion`s reais (`EfiConventionalMemory >= 1 MB`) entregues pelo nosso Bootloader UEFI.
2. Escolhemos a maior região contígua livre, reservamos os primeiros **16 MB** para o **Kernel Heap (`linked_list_allocator`)**, habilitando `Box`, `Vec` e `String` no bare-metal.
3. O restante de todas as regiões físicas alimenta o **`PhysicalFrameAllocator`**, que entrega páginas físicas de **4 KB (`alloc_frame()`)** alinhadas e zeradas — base essencial para criarmos tabelas de paginação dinâmicas e drivers reais (PCIe/NVMe/AHCI/USB) nas próximas etapas.
