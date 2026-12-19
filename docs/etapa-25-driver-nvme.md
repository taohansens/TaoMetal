# Etapa 25: Driver Nativo de Disco NVMe (PCIe + DMA)

Nesta etapa implementamos um driver nativo **NVMe (Non-Volatile Memory Express)** do zero em Rust sobre PCIe MMIO, compatível tanto com QEMU (`-device nvme`) quanto com SSDs M.2 reais (como no AMD Ryzen 7 5800X).

## Arquitetura do Driver (`nvme.rs`)

1. **Descoberta PCIe & Bus Master DMA ([pci.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/pci.rs))**:
   - Localiza dispositivos PCI com `Class=0x01`, `Subclass=0x08`, `ProgIF=0x02` (`NVME SSD`).
   - Habilita **Memory Space** (bit 1) e **Bus Master** (bit 2) no PCI Command Register (`0x04`) e lê o `BAR0` 64-bits.
2. **Reset & Filas Admin (`ASQ` / `ACQ`)**:
   - Reseta o controlador (`CC.EN = 0` -> aguarda `CSTS.RDY = 0`), aloca frames 4KB para Submission/Completion Queues (64 entradas), configura `AQA`, `ASQ`, `ACQ` e reabilita (`CC = 0x0046_0001`).
3. **Identify & I/O Queues**:
   - Executa `Identify Controller` (`CNS=1`, obtendo Modelo e Serial) e `Identify Namespace 1` (`CNS=0`, obtendo tamanho de setor e capacidade total).
   - Cria a fila de I/O (`Create I/O CQ` opcode `0x05` + `Create I/O SQ` opcode `0x01`, `QID=1`).
4. **Leitura e Escrita por DMA (`read_lba` / `write_lba`)**:
   - Submete comandos NVM (`0x02` Read / `0x01` Write) via Doorbell MMIO direto (`BAR0 + 0x1000`) com transferência DMA por PRP1 para frames físicos 4KB.

## Arquivos modificados
- [kernel/src/nvme.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/nvme.rs)
- [kernel/src/pci.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/pci.rs) (`pci_write32`)
- [kernel/src/paging.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/paging.rs) (`ensure_mmio_mapped` 4 níveis `PML4->PDPT->PD`)
- [kernel/src/main.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/main.rs) (`nvme::init()` no boot + comando `disk`)
- [run_qemu.sh](file:///e:/TEMP/TaoOs/TaoMetal/run_qemu.sh) (`tao_nvme.img` + `-device nvme`)

## Resultado observado (QEMU + KVM no Ryzen 7 5800X)
- `NVME: QEMU NVME CTRL | SN: TAONVME01 | 16 MB (32768 SETORES X 512B)`
- `DMA READ LBA 0 OK! MBR/BOOT SIG=0X0000`
