# Etapa 27: Driver Nativo SATA/AHCI (HDD & SSD SATA via DMA)

Nesta etapa implementamos o driver **SATA/AHCI** ([ahci.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/ahci.rs)) e o conectamos à abstração `BlockDevice` ([storage.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/storage.rs)), permitindo que o **TaoFS** rode nativamente tanto em **NVMe** quanto em **HDD/SSD SATA**.

## Como funciona (`ahci.rs`)

1. **Descoberta PCIe & ABAR (`BAR5`)**:
   - Localiza o controlador `Class=0x01`, `Subclass=0x06`, `ProgIF=0x01` (`SATA/AHCI`), habilita `Memory Space + Bus Master DMA` e mapeia `BAR5` (`ABAR`) via `paging::ensure_mmio_mapped(abar)`.
2. **HBA & Port Rebase**:
   - Habilita `GHC.AE = 1`, varre `PI` (Ports Implemented) procurando portas ativas com assinatura `0x0000_0101` (SATA drive) e aloca `CLB`, `FB` e `CTBA` em frames 4KB alinhados para DMA.
3. **Comandos ATA FIS (`Register - Host to Device 0x27`)**:
   - `ATA_CMD_IDENTIFY` (`0xEC`): lê o modelo, capacidade LBA48 e detecta pela word 217 se a mídia é **HDD rotacional** ou **SSD**.
   - `ATA_CMD_READ_DMA_EX` (`0x25`) e `ATA_CMD_WRITE_DMA_EX` (`0x35`): leitura/escrita por DMA direto via PRDT.
4. **Seleção no Shell**:
   - `disk` lista NVMe e AHCI; `disk nvme` ou `disk ahci` alterna o disco ativo usado pelo `TaoFS`.
