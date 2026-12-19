# Etapa 33: Apps Reais em Rust `no_std` Carregados do `TaoFS` -> Ring 3 (Fase 2)

Nesta etapa criamos o primeiro aplicativo independente em Rust `no_std` fora do kernel ([apps/hello_app](file:///e:/TEMP/TaoOs/TaoMetal/apps/hello_app/src/main.rs)), gravamos no **TaoFS** (NVMe/AHCI) e executamos isolado em **Ring 3**.

## Como funciona

1. **App User-Space ([apps/hello_app](file:///e:/TEMP/TaoOs/TaoMetal/apps/hello_app/Cargo.toml))**:
   - Compilado com `relocation-model=pic` e `link.ld` ancorado em `0x10_0000_0000` -> extraído como binário flat (`hello.bin`, **336 bytes**).
   - Faz syscalls reais (`sys_time_us`, `sys_write`, `sys_exit(77)`).
2. **Persistência & Execução (`install` e `run <app>`)**:
   - `install` grava `hello.bin` no **TaoFS** (NVMe ou AHCI).
   - `run hello.bin` lê o binário direto do SSD via `taofs::get()` (DMA), mapeia em `0x10_0000_0000` (`PAGE_USER`) e salta para Ring 3.

## Resultado observado (QEMU + KVM no Ryzen 7 5800X)
- `[EXEC] CARREGANDO 'HELLO.BIN' DO TAOFS (LBA=176, 336B) -> RING 3...`
- `[HELLO.BIN] APP RUST NO_STD CARREGADO DO TAOFS EM RING 3!`
- `[EXEC] 'HELLO.BIN' ENCERROU COM EXIT_CODE=77`
