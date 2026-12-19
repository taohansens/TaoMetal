# Etapa 35: Multi-Tarefa Preemptiva em Ring 3 com `CR3` Isolado (Fase 4)

Nesta etapa fechamos a arquitetura de processos do **TaoMetal** com **preempção real por hardware** via LAPIC Timer (`IRQ0` vetor `0x20`) e **espaços de endereço isolados por processo (`CR3`)**.

## Como funciona (`sched.rs` + `paging.rs` + `idt.rs`)

1. **`CR3` Próprio por Processo ([paging.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/paging.rs))**:
   - `create_user_pml4` cria uma `PML4` e `PDPT` independentes para cada tarefa, com `PDPT[64]` (`0x10_0000_0000`) apontando para páginas físicas exclusivas daquele processo.
2. **Context Switch Preemptivo ([idt.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/idt.rs) + [sched.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/sched.rs))**:
   - `irq_stub_0` salva todos os 15 registradores de propósito geral sobre o frame de interrupção (`TaskFrame`, 160 bytes alinhados em 16B).
   - `sched::on_timer_tick` salva o `RSP` da tarefa atual, troca `CR3` para a próxima tarefa pronta e retorna o novo `RSP` para o `iretq` retomar exatamente de onde a outra tarefa parou.
   - Ao terminar todos os processos via `SYS_EXIT`, o kernel restaura `KERNEL_PML4`, recoloca o LAPIC em modo **Tickless** e retorna ao shell `TAO>`.

## Comando no Shell
- `mt`: executa 2 processos Ring 3 concorrentes (`[TASK 0]` e `[TASK 1]`) alternados preemptivamente pelo LAPIC Timer e exibe o total de trocas de contexto `CR3`.

## Resultado observado (QEMU + KVM no Ryzen 7 5800X)
- `[TASK 0] RING3 PREEMPT` / `[TASK 1] RING3 PREEMPT` alternando em hardware
- `[SCHED] MULTITAREFA PREEMPTIVA CONCLUIDA (834 TROCAS DE CONTEXTO CR3!)`
