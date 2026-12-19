# Etapa 21: Compute-Follows-Data (Mover a Função, não os Dados)

Em sistemas operacionais tradicionais, quando o escalonador move uma thread para outro núcleo, megabytes de dados precisam atravessar o barramento (L3/Infinity Fabric/RAM) invalidando linhas de cache L1/L2.

## Arquitetura no TaoOS (`cfd.rs`)

1. **Localidade de Cache (`owner_apic`)**:
   - Um buffer de **256 KB** (que cabe inteiro na cache L2 privada de um núcleo) é aquecido e mantido residente no **Core 1**.
2. **Cápsula de Execução de 64 Bytes (`ComputeCapsule`)**:
   - Struct alinhada exatamente em 1 cache line (`#[repr(C, align(64))]`) contendo o ponteiro da função (`func`), ponteiro/tamanho dos dados e argumento.
3. **Despacho por IPI Direcionado (`apic::send_ipi`)**:
   - Em vez de puxar 256 KB pela RAM ou acordar todos os núcleos, o BSP envia um **IPI direcionado (vetor `0x22`) apenas para o Core 1**.
   - O Core 1 executa a função diretamente na sua própria cache L1/L2 quente e devolve apenas os 8 bytes de resultado.

## Arquivos modificados
- [kernel/src/cfd.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/cfd.rs)
- [kernel/src/apic.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/apic.rs) (`send_ipi`)
- [kernel/src/smp.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/smp.rs) (`cfd::poll`)
- [kernel/src/main.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/main.rs) (comando `cfd`)

## Resultado observado (QEMU + KVM no Ryzen 7 5800X)
- `[CFD] CAPSULA 64B -> CORE 1 (256 KB EM L2 QUENTE): 67 US (CSUM=0X5190EC52993C2516)`

