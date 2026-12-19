# Etapa 20: Live Kernel Hot-Patching Atômico (Zero-Reboot)

Nesta etapa implementamos atualização de código do próprio kernel em execução (**Ring 0**) sem reiniciar a máquina e sem perder estado.

## Como funciona no hardware (`hotpatch.rs`)

1. **Função Patchável no `.text` (`live_kernel_service_stub`)**:
   - Alinhada em 16 bytes com espaço reservado (`lea rax, [rdi + 10]; ret; nop...`).
   - Inicialmente executa **V1** (`f(42) = 52`).
2. **Barreira Quiescente Multi-Core (`IPI` + `PATCH_BARRIER`)**:
   - O BSP levanta `PATCH_BARRIER = true` e dispara `apic::wake_all_aps()` (IPI vetor `0x22`).
   - Todos os núcleos secundários (APs) entram em `check_quiescent_barrier()` ([smp.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/smp.rs)), confirmam em `QUIESCENT_ACK` e aguardam com `pause` até a troca terminar — garantindo que nenhum núcleo execute instruções parcialmente escritas.
3. **Reescrita Atômica em `.text` (`CR0.WP`)**:
   - O BSP limpa temporariamente o bit `WP` (Write Protect, bit 16) de `CR0`, escreve os 12 bytes de máquina `48 B8 <addr> FF E0` (`movabs rax, target_addr; jmp rax`) direto sobre `live_kernel_service_stub`, restaura `CR0` e executa `cpuid` (instrução serializadora que limpa o pipeline/prefetch de instruções).
   - Libera `PATCH_BARRIER = false` e alterna ao vivo entre `live_kernel_service_v2` (`f(42) = 1126`) e `live_kernel_service_v1` (`f(42) = 52`).

## Arquivos modificados
- [kernel/src/hotpatch.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/hotpatch.rs)
- [kernel/src/smp.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/smp.rs)
- [kernel/src/main.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/main.rs) (comando `patch`)

## Resultado observado (QEMU + KVM no Ryzen 7 5800X)
- `STUB=0X202E00 -> V2=0X203E50 (3 APS PAUSADOS)`
- `ANTES F(42)=52 -> DEPOIS F(42)=1126 | DOWNTIME: 120000 NS (120 US)`

