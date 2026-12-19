# Etapa 26: TaoFS — Sistema de Arquivos CoW + Hash O(1) + Deduplicação

Nesta etapa construímos uma camada unificada de armazenamento ([storage.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/storage.rs)) e o **TaoFS** ([taofs.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/taofs.rs)) sobre o driver NVMe (pronto também para HDD/SSD SATA via AHCI).

## Diferenciais do TaoFS

1. **Abstração `BlockDevice` ([storage.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/storage.rs))**:
   - Desacopla o sistema de arquivos do hardware (`NvmeBlockDevice`, extensível para `AhciBlockDevice` com `is_rotational()`).
2. **Copy-on-Write + Superblock Ping-Pong (`LBA 8` / `LBA 16`)**:
   - Nunca sobrescreve blocos de dados ou índice *in-place*. Toda escrita grava em novos LBAs sequenciais (`next_free_lba`, ótimo tanto para SSD quanto para HDD) e alterna atomicamente o Superblock ativo (`gen++`) com checksum FNV-1a.
3. **Deduplicação Automática por Conteúdo**:
   - Se um novo arquivo tiver o mesmo `content_hash` e tamanho de outro já existente, o TaoFS aponta direto para o mesmo `data_lba` sem duplicar bytes no disco.
4. **Time-Travel em Disco (`fs rollback`)**:
   - Como a geração anterior não foi destruída, `fs rollback` volta instantaneamente para o Superblock `N-1`.

## Comandos no Shell
- `fs format`
- `fs put <nome> <texto>`
- `fs ls`
- `fs get <nome>`
- `fs rollback`

## Resultado observado (QEMU + KVM no Ryzen 7 5800X)
- `[TAOFS] GEN=4 | 3 ARQUIVO(S):`
- `A.TXT (9B, LBA=32, HASH=0X237072402BE9CC3F)`
- `B.TXT (10B, LBA=48, HASH=0X94DA2EA916EDFFAF)`
- `C.TXT (9B, LBA=32, HASH=0X237072402BE9CC3F)` (deduplicação real no mesmo `LBA=32`)
