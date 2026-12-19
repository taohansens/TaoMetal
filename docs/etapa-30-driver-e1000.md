# Etapa 30: Driver de Rede Nativo Intel `e1000` (`[8086:100E]`) + ARP/ICMP

Nesta etapa implementamos o driver bare-metal da placa de rede **Intel 82540EM (`e1000`)** sobre PCIe MMIO + DMA ([e1000.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/e1000.rs)) e uma pilha de rede enxuta **Ethernet / ARP / IPv4 / ICMP** ([net.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/net.rs)).

## Como funciona

1. **Descoberta PCIe & Anéis DMA (`e1000.rs`)**:
   - Localiza `8086:100E`, habilita `Memory Space + Bus Master DMA`, mapeia o `BAR0` via `paging::ensure_mmio_mapped(bar0)`.
   - Reseta o controlador (`CTRL.RST`), lê o MAC de `RAL0`/`RAH0`, e configura anéis de **32 descritores RX e 32 descritores TX** com buffers de 4 KB para DMA direto.
2. **Pilha ARP + ICMP Ping (`net.rs`)**:
   - Resolve o MAC do Gateway `10.0.2.2` via **ARP Request Broadcast**.
   - Monta e envia um **ICMP Echo Request** (`payload = "TaoOS-Metal!"`), aguarda o **Echo Reply** no anel RX e mede o **RTT em microssegundos** via `RDTSC`.

## Arquivos modificados
- [kernel/src/e1000.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/e1000.rs)
- [kernel/src/net.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/net.rs)
- [kernel/src/main.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/main.rs) (comando `ping`)
- [run_qemu.sh](file:///e:/TEMP/TaoOs/TaoMetal/run_qemu.sh) (`-netdev user,id=net0 -device e1000,netdev=net0`)

## Resultado observado (QEMU + KVM no Ryzen 7 5800X)
- `[OK] INTEL E1000 NIC: MAC 52:54:00:12:34:56`
- `[E1000 NET] PING 10.0.2.2 OK! GW_MAC=52:55:0A:00:02:02 | RTT=79 US | PAYLOAD=OK`
