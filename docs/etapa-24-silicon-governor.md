# Etapa 24: Adaptive Silicon Governor (Auto-Tuning em Tempo Real)

Em vez de escalonar todas as tarefas cegamente para todos os núcleos, o TaoOS usa telemetria de silício (`RDTSC`) em malha fechada para classificar cada carga de trabalho antes de distribuí-la:

## Como funciona (`governor.rs`)

1. **Micro-Amostra de Silício (256 acessos)**:
   - Mede a latência real por operação em nanossegundos (`sample_ns_per_op`).
2. **Decisão Adaptativa**:
   - **Carga `CPU-BOUND` (`< 15 ns/op`)**: alta taxa de ALU/registradores sem gargalo de RAM -> o Governor escala para **todos os núcleos ativos (`N/N`)** via `workqueue::run_parallel_work`.
   - **Carga `MEM-BOUND` (`>= 15 ns/op`)**: pointer-chasing dependente após `clflush` + `mfence` (derrotando o hardware prefetcher e OoO para medir latência real de DRAM) -> o Governor limita a concorrência (`<= 2` núcleos) para evitar contenção no controlador de memória e economizar energia.

## Arquivos modificados
- [kernel/src/governor.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/governor.rs)
- [kernel/src/main.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/main.rs) (comando `gov`)

## Resultado observado (QEMU + KVM no Ryzen 7 5800X)
- `CARGA A (CPU-BOUND): 0 NS/OP -> 4/4 CPUS | 3836 US`
- `CARGA B (MEM-BOUND): 18 NS/OP -> 2/4 CPUS | 136 US`
