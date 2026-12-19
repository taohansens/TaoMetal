# Etapa 38: Hardening de Segurança em Hardware + Bateria de Testes Automatizados (CI)

Nesta etapa adicionamos proteções reais de silício x86_64 ([arch/security.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/arch/security.rs)) e uma bateria automatizada de testes bare-metal executável tanto no shell (`test`) quanto em CI headless (`./test_ci.sh`).

## 1. Segurança em Hardware (`arch/security.rs`)
- **`CR0.WP`**: impede sobrescrita acidental de páginas Read-Only em Ring 0.
- **`IA32_EFER.NXE`**: bloqueia execução de código em Heap, Stack, Framebuffer e MMIO.
- **`CR4.SMEP`**: impede Ring 0 de executar qualquer página de usuário (`ret2usr`).
- **`CR4.SMAP` + `stac`/`clac`**: impede Ring 0 de ler/escrever memória Ring 3 fora das janelas explícitas `begin_user_access()` / `end_user_access()` em [core/uring.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/core/uring.rs).
- **`CR4.UMIP`**: bloqueia instruções `sgdt`/`sidt`/`sldt`/`str` em Ring 3.
- **Ativação Multi-Core**: aplicado no BSP e em todos os APs em [arch/smp.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/arch/smp.rs).

## 2. Bateria de Testes Automatizados (`core/selftest.rs` + `test_ci.sh`)
Valida 10 subsistemas reais em hardware:
1. `MEM_FRAME_HEAP` (Bitmap + Per-CPU Box)
2. `TSC_RTC_RDRAND` (frequência, relógio CMOS, entropia HW)
3. `SECURITY_HW_GUARD` (`WP`, `NXE`, rejeição de ponteiro kernel em syscall)
4. `RING3_SYSCALL_EXIT` (`sys_write` + `sys_exit(42)`)
5. `RING3_FAULT_ISOLATE` (`#GP` vetor 13 contido sem derrubar o kernel)
6. `RING3_PREEMPT_MT` (trocas de contexto `CR3` via LAPIC Timer)
7. `DISK_DMA_READ` (leitura LBA 0 NVMe/AHCI)
8. `TAOFS_COW_DEDUP` (gravação, deduplicação e rollback)
9. `NET_ARP_ICMP_PING` (`10.0.2.2` via Intel `e1000`)
10. `NET_UDP_DNS` (`google.com` via `10.0.2.3:53`)

Execute direto do terminal WSL com `./test_ci.sh`!
