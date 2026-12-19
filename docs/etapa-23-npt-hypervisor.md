# Etapa 23: Hipervisor com NPT (Nested Page Tables no AMD-V SVM)

Nesta etapa evoluímos o Hypervisor Bare-Metal ([vmx.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/vmx.rs)) para isolar a memória da MicroVM em **2 níveis de paginação no silício** usando **AMD-V NPT (Nested Page Tables)**.

## Como funciona no hardware (`vmx.rs`)

1. **Detecção (`CPUID 0x8000_000A` bit 0)**:
   - Verifica se a CPU expõe `NP` (Nested Paging).
2. **Tabela Aninhada `N_CR3` (`build_npt_tables`)**:
   - Constrói `nPML4 -> nPDPT -> nPD -> nPT` com a flag `User` (bit 2) habilitada em todos os níveis (requisito da arquitetura AMD-V NPT).
   - Remapeia o endereço físico do Guest **GPA `0x4000_0000` (1 GB)** para um frame físico isolado do Host (**HPA `guest_data_phys`**).
3. **Execução na MicroVM (`vmrun`)**:
   - O VMCB configura `NP_ENABLE = 1` (offset `0x090`), `N_CR3` (offset `0x0B0`) e `G_PAT` (offset `0x5E8`).
   - O Guest escreve a assinatura `0x7A00_BEEF_CAFE_0023` no endereço `0x4000_0000` e sai via `VMMCALL` (`EXIT=0X81`).
   - O Host lê `guest_data_phys` e confirma que a MMU de 2 níveis traduziu a escrita do Guest com isolamento completo (`NPT=OK (2-LEVEL ISOLADO)`).

## Arquivos modificados
- [kernel/src/vmx.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/vmx.rs)
- [kernel/src/main.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/main.rs) (comando `vmx`)

## Resultado observado (QEMU + KVM no Ryzen 7 5800X)
- `[AMD-V SVM+NPT] VMLAUNCH/VMRUN OK! EXIT=0X81 | NPT=OK (2-LEVEL ISOLADO)`

