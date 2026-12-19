# Etapa 22: Time-Travel / Rollback Instantâneo via Page Table Dirty Bits (`CoW`)

Em vez de copiar toda a memória de uma sandbox para fazer backup, o TaoOS usa os bits nativos da MMU x86_64 (**Read/Write bit 1** e **Dirty bit 6**) para rastrear e reverter apenas as páginas modificadas.

## Fluxo no Silício (`cow.rs` + `idt.rs` + `paging.rs`)

1. **Snapshot em Microssegundos (`T=0`)**:
   - Uma região de 64 KB (16 páginas de 4 KB) em `0x20_0000_0000` tem os bits `RW` (bit 1) e `Dirty` (bit 6 = `0x40`) limpos nas PTEs e invalidadas via `invlpg`.
   - `CR0.WP` (Write Protect, bit 16) garante que até mesmo o Ring 0 respeite páginas Read-Only.
2. **Copy-on-Write via `#PF` Recuperável (`T=1`)**:
   - Ao corromper 3 páginas (índices `2`, `7` e `13`), a primeira escrita em cada página dispara um **`#PF` (Vetor 14)** real de hardware.
   - `isr_stub_14` ([idt.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/idt.rs)) chama `tao_metal_try_cow_pf(cr2)` -> salva apenas a página limpa em um frame de backup, libera `PTE_WRITABLE`, executa `invlpg` e retorna via `iretq` para a instrução de escrita continuar (momento em que a CPU marca automaticamente o bit **`Dirty = 1`** na PTE).
3. **Rollback Seletivo (`T=2`)**:
   - O kernel varre as 16 PTEs verificando o bit **`Dirty` (0x40)**, restaura **somente as 3 páginas sujas** e valida o checksum original.

## Arquivos modificados
- [kernel/src/cow.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/cow.rs)
- [kernel/src/paging.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/paging.rs) (`map_cow_region`)
- [kernel/src/idt.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/idt.rs) (`isr_stub_14` recuperável)
- [kernel/src/main.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/main.rs) (comando `cow`)

## Resultado observado (QEMU + KVM no Ryzen 7 5800X)
- `SNAPSHOT=0 US | #PF COW=3 | DIRTY=3/16 PGS`
- `ROLLBACK=0 US (APENAS SUJAS) | CHECKSUM=OK`

