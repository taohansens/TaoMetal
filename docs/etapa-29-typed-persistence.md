# Etapa 29: Typed / Zero-Parse Persistence

Em sistemas operacionais tradicionais, structs de memória são convertidas em JSON/texto para gravar em disco e depois passam por um *parser* lento na leitura.

## Arquitetura no TaoOS (`typedfs.rs`)

1. **Trait `TypedRecord` + `SCHEMA_HASH`**:
   - Cada struct `#[repr(C)]` carrega uma assinatura de schema em tempo de compilação (`KernelProfile::SCHEMA_HASH`).
2. **Zero-Parse Load/Save (`save_typed` / `load_typed`)**:
   - Grava o cabeçalho `TypedHeader` (`magic`, `schema_hash`, `payload_size`) + bytes binários nativos direto no **TaoFS** (herdando CoW Ping-Pong e deduplicação em NVMe/AHCI).
   - Na leitura, valida `SCHEMA_HASH` e tamanho em O(1) e restaura a struct direto na memória em **0 ciclos de parse**.

## Arquivos modificados
- [kernel/src/typedfs.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/typedfs.rs)
- [kernel/src/paging.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/paging.rs) (zerando `PML4`/`PDPT` em `init()`)
- [kernel/src/main.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/main.rs) (comando `typed`)

## Resultado observado (QEMU + KVM no Ryzen 7 5800X)
- `[TYPED ZERO-PARSE] TAOOS-ZERO-PARSE | BOOT_COUNT=8 | GEN=9 LBA=144 | LOAD=4846 US`
