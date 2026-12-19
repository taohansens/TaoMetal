# Etapa 18 — Hypervisor Bare-Metal Nativo (`Intel VT-x / VMX`)

**Arquivos principais:**
- `kernel/src/vmx.rs` (`VMXON`, `VMCLEAR`, `VMPTRLD`, `VMCS`, `VMLAUNCH`, `VMXOFF`)
- `kernel/src/main.rs` (comando `vmx`)

---

## 1. Unificando `TaoMetal` + `TaoWorker` direto no Silício
No projeto `TaoWorker`, o Linux/KVM fazia o papel de *Hypervisor* (Ring -1). Agora o próprio **TaoOS (`TaoMetal`)** implementa as instruções nativas de virtualização da Intel:
1. Verifica `CPUID.1:ECX[5]` (`VMX`) e destrava `IA32_FEATURE_CONTROL` (`0x3A`).
2. Ajusta `CR0`/`CR4` com os bits fixos de VMX e liga `CR4.VMXE` (bit 13).
3. Aloca as regiões **VMXON** e **VMCS** (4 KB) preenchidas com o `RevisionID` de `IA32_VMX_BASIC` (`0x480`).
4. Executa `vmxon` → `vmclear` → `vmptrld` → `vmwrite` (configurando Guest 64-bits + Host `vmx_exit_stub`) → **`vmlaunch`**.
5. A MicroVM executa `vmcall` em *VMX Non-Root Mode*, gera `VMExit` (`reason = 18`), retorna ao `vmx_exit_stub` e finaliza com `vmxoff`!
