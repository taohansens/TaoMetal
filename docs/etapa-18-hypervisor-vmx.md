# Etapa 18 — Hypervisor Bare-Metal Nativo (`Intel VT-x / VMX` e `AMD-V / SVM`)

**Arquivos principais:**
- `kernel/src/vmx.rs` (`VMXON`/`VMLAUNCH` para Intel e `VMCB`/`VMRUN` para AMD)
- `kernel/src/main.rs` (comando `vmx`)

---

## 1. Unificando `TaoMetal` + `TaoWorker` direto no Silício (Intel & AMD)
No projeto `TaoWorker`, o Linux/KVM fazia o papel de *Hypervisor* (Ring -1). Agora o próprio **TaoOS (`TaoMetal`)** implementa as instruções nativas de virtualização tanto da **Intel** quanto da **AMD**:
- **Intel VT-x (`VMX`)**: `VMXON` → `VMCLEAR` → `VMPTRLD` → `VMCS` 64-bits → **`VMLAUNCH`** → `VMCALL` (`Exit Reason = 18`) → `VMXOFF`.
- **AMD-V (`SVM`)**: `EFER.SVME` → `HSAVE` (`0xC001_0117`) → `VMCB` (`ASID=1`, estado 64-bits) → **`VMRUN`** → `VMMCALL` (`Exit Code = 0x81`).

### Resultado Observado (`AMD Ryzen 7 5800X` via KVM Nested)
- **`[AMD-V SVM] VMLAUNCH/VMRUN OK! MICROVM EXIT REASON=0X81`** (`0x81` = `VMEXIT_VMMCALL` oficial do manual AMD64!)


