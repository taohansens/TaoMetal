# Etapa 32: Ring 3 Isolado, ABI de Syscalls e Contenção de Falhas (Fase 1)

Nesta etapa removemos o servidor HTTP hardcoded de Ring 0 ([net.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/net.rs)) e estruturamos a base segura e isolada para execução de aplicações em **User-Space (Ring 3)**.

## O que foi implementado

1. **ABI Mínima de Syscalls ([uring.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/uring.rs))**:
   - `SYS_WRITE (1)`: recebe `(user_ptr, len)` e valida estritamente se o ponteiro está dentro da janela permitida do usuário (`0x10_0000_0000 .. 0x10_0000_4000`), impedindo vazamento de memória do kernel.
   - `SYS_TIME_US (2)`: retorna o tempo em microssegundos via `RDTSC`.
   - `SYS_EXIT (60)`: encerra o processo com `exit_code` e retorna limpo ao shell (`sti`).
2. **Contenção de Falhas em Hardware ([idt.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/idt.rs))**:
   - `tao_metal_exception_handler` verifica `frame.cs & 3 == 3`. Se uma exceção (`#GP`, `#PF`, `#UD`, `#DE`) ocorrer em Ring 3, o kernel **mata apenas o processo faltoso** (`abort_user_process`) e retorna ao shell sem travar o SO.
3. **Limpeza do Ring 0**:
   - `net.rs` agora mantém apenas a pilha de transporte/rede (`ping` e `dns`).

## Comandos no Shell
- `ring3`: executa app seguro em Ring 3 (`sys_write` + `sys_exit(42)`).
- `ring3 fault`: executa app malicioso tentando `cli` em Ring 3 -> CPU dispara `#GP` (vetor 13), o kernel isola a falha e retorna intacto ao shell.

## Resultado observado (QEMU + KVM no Ryzen 7 5800X)
- `ring3`: `[RING 3] OLA ISOLADO DO USER-SPACE!` + `[KERNEL] PROCESSO RING 3 ENCERROU COM EXIT_CODE=42`
- `ring3 fault`: `[KERNEL ISOLAMENTO] PROCESSO RING 3 MORTALIZADO POR FALHA #13 EM RIP=0X1000000000 (KERNEL INTACTO!)`
