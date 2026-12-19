# Etapa 28: Memory-Mapped Persistence (`mmap` via `#PF` + Dirty Bits)

Nesta etapa transformamos o disco NVMe/AHCI em uma extensão transparente da memória virtual (`0x30_0000_0000`), eliminando cópias e chamadas tradicionais `read()`/`write()`.

## Como funciona no silício (`mmapfs.rs`)

1. **Alocação Virtual sob Demanda ([paging.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/paging.rs))**:
   - `alloc_mmap_pt` cria a Page Table para `0x30_0000_0000` (`PDPT[192]`) com todas as entradas inicialmente zeradas (`Present = 0`).
2. **Demand Load via `#PF` ([idt.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/idt.rs))**:
   - Ao ler ou escrever em um endereço dessa janela, a CPU dispara `#PF` (Vetor 14) -> `mmapfs::try_handle_pf(cr2)` aloca um frame 4KB, lê o bloco do disco ativo (NVMe ou AHCI) via DMA e mapeia a PTE com `Dirty = 0`.
3. **Sync Seletivo por Bit `Dirty` (`0x40`)**:
   - Páginas apenas lidas mantêm `Dirty = 0` e nunca são regravadas.
   - Páginas escritas têm o bit `Dirty` (`1 << 6`) ligado automaticamente pela MMU e são gravadas de volta via DMA no `sync()`.

## Arquivos modificados
- [kernel/src/mmapfs.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/mmapfs.rs)
- [kernel/src/paging.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/paging.rs) (`alloc_mmap_pt`)
- [kernel/src/idt.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/idt.rs) (`mmapfs::try_handle_pf`)
- [kernel/src/main.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/main.rs) (comando `mmap`)

## Resultado observado (QEMU + KVM no SATA AHCI)
- `[MMAP PERSIST] DEMAND #PF=2 | DIRTY FLUSHED=1/4 PGS`
- `[MMAP PERSIST] SYNC=4072 US | RELEITURA POS-EVICTION=OK (PERSISTIDO!)`
