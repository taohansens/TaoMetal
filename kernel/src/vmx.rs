use crate::mem;
use core::arch::{asm, global_asm};

const IA32_FEATURE_CONTROL: u32 = 0x3A;
const IA32_VMX_BASIC: u32 = 0x480;
const IA32_VMX_PINBASED_CTLS: u32 = 0x481;
const IA32_VMX_PROCBASED_CTLS: u32 = 0x482;
const IA32_VMX_EXIT_CTLS: u32 = 0x483;
const IA32_VMX_ENTRY_CTLS: u32 = 0x484;
const IA32_VMX_CR0_FIXED0: u32 = 0x486;
const IA32_VMX_CR0_FIXED1: u32 = 0x487;
const IA32_VMX_CR4_FIXED0: u32 = 0x488;
const IA32_VMX_CR4_FIXED1: u32 = 0x489;

#[inline]
unsafe fn rdmsr(msr: u32) -> u64 {
    let lo: u32;
    let hi: u32;
    asm!("rdmsr", in("ecx") msr, out("eax") lo, out("edx") hi, options(nomem, nostack));
    ((hi as u64) << 32) | (lo as u64)
}

#[inline]
unsafe fn wrmsr(msr: u32, val: u64) {
    asm!(
        "wrmsr",
        in("ecx") msr,
        in("eax") (val as u32),
        in("edx") ((val >> 32) as u32),
        options(nomem, nostack)
    );
}

#[inline]
unsafe fn vmwrite(field: u64, val: u64) {
    asm!("vmwrite {}, {}", in(reg) field, in(reg) val, options(nostack));
}

#[inline]
unsafe fn vmread(field: u64) -> u64 {
    let val: u64;
    asm!("vmread {}, {}", out(reg) val, in(reg) field, options(nostack));
    val
}

#[inline]
fn has_vmx() -> bool {
    let ecx: u32;
    unsafe {
        asm!(
            "push rbx",
            "mov eax, 1",
            "cpuid",
            "pop rbx",
            out("ecx") ecx,
            out("eax") _,
            out("edx") _,
            options(nomem, preserves_flags)
        );
    }
    (ecx & (1 << 5)) != 0
}

fn adjust_controls(val: u64, msr: u64) -> u64 {
    let allowed0 = msr & 0xFFFF_FFFF;
    let allowed1 = msr >> 32;
    (val | allowed0) & allowed1
}

static mut HOST_SAVED_RSP: u64 = 0;

extern "C" {
    fn vmx_guest_payload();
    fn vmx_launch_trampoline();
    fn vmx_exit_stub();
}

global_asm!(
    r#"
    .global vmx_guest_payload
    vmx_guest_payload:
        // Roda dentro do VMX Non-Root Mode (MicroVM nativa no hardware!)
        vmcall
        hlt

    .global vmx_launch_trampoline
    vmx_launch_trampoline:
        push rbx
        push rbp
        push r12
        push r13
        push r14
        push r15
        mov [rip + {saved_rsp}], rsp
        mov rax, 0x6C14
        vmwrite rax, rsp
        vmlaunch
        // Se vmlaunch falhar, restaura e retorna
        pop r15
        pop r14
        pop r13
        pop r12
        pop rbp
        pop rbx
        ret

    .global vmx_exit_stub
    vmx_exit_stub:
        mov rsp, [rip + {saved_rsp}]
        pop r15
        pop r14
        pop r13
        pop r12
        pop rbp
        pop rbx
        ret
    "#,
    saved_rsp = sym HOST_SAVED_RSP
);

pub enum VmxStatus {
    NotSupported,
    BiosLocked,
    Launched { exit_reason: u64 },
}

/// Inicializa o Hypervisor Bare-Metal nativo (Intel VT-x):
/// VMXON -> VMCLEAR -> VMPTRLD -> VMCS 64-bits -> VMLAUNCH -> VMExit (VMCALL) -> VMXOFF.
pub fn probe_and_launch_vm() -> VmxStatus {
    if !has_vmx() {
        return VmxStatus::NotSupported;
    }

    unsafe {
        // 1. Verifica / habilita IA32_FEATURE_CONTROL (0x3A)
        let fc = rdmsr(IA32_FEATURE_CONTROL);
        if (fc & 1) == 0 {
            wrmsr(IA32_FEATURE_CONTROL, fc | 0x5); // Lock + Enable VMX outside SMX
        } else if (fc & 0x4) == 0 {
            return VmxStatus::BiosLocked;
        }

        // 2. Ajusta CR0 e CR4 conforme requisitos fixos de VMX + liga CR4.VMXE (bit 13)
        let mut cr0: u64;
        let mut cr4: u64;
        let cr3: u64;
        asm!("mov {}, cr0", out(reg) cr0, options(nomem, nostack));
        asm!("mov {}, cr4", out(reg) cr4, options(nomem, nostack));
        asm!("mov {}, cr3", out(reg) cr3, options(nomem, nostack));

        cr0 = (cr0 | rdmsr(IA32_VMX_CR0_FIXED0)) & rdmsr(IA32_VMX_CR0_FIXED1);
        cr4 = ((cr4 | (1 << 13)) | rdmsr(IA32_VMX_CR4_FIXED0)) & rdmsr(IA32_VMX_CR4_FIXED1);
        asm!("mov cr0, {}", in(reg) cr0, options(nostack));
        asm!("mov cr4, {}", in(reg) cr4, options(nostack));

        // 3. Aloca regiões VMXON e VMCS (4 KB) com Revision ID de IA32_VMX_BASIC
        let rev_id = (rdmsr(IA32_VMX_BASIC) & 0x7FFF_FFFF) as u32;
        let vmxon_phys = mem::alloc_frame().expect("Sem frame VMXON");
        let vmcs_phys = mem::alloc_frame().expect("Sem frame VMCS");
        let guest_stack = mem::alloc_frame().expect("Sem frame Guest Stack") + 4096;

        *(vmxon_phys as *mut u32) = rev_id;
        *(vmcs_phys as *mut u32) = rev_id;

        asm!("vmxon [{}]", in(reg) &vmxon_phys, options(nostack));
        asm!("vmclear [{}]", in(reg) &vmcs_phys, options(nostack));
        asm!("vmptrld [{}]", in(reg) &vmcs_phys, options(nostack));

        // 4. Configura controles mínimos de VMCS 64-bits
        vmwrite(0x4000, adjust_controls(0, rdmsr(IA32_VMX_PINBASED_CTLS)));
        vmwrite(0x4002, adjust_controls(0, rdmsr(IA32_VMX_PROCBASED_CTLS)));
        vmwrite(0x400C, adjust_controls(1 << 9, rdmsr(IA32_VMX_EXIT_CTLS)));  // Host address-space size (64-bit)
        vmwrite(0x4012, adjust_controls(1 << 9, rdmsr(IA32_VMX_ENTRY_CTLS))); // IA-32e mode guest (64-bit)

        // Estado do Guest (64-bit)
        vmwrite(0x6800, cr0);
        vmwrite(0x6802, cr3);
        vmwrite(0x6804, cr4);
        vmwrite(0x0802, 0x08); // Guest CS
        vmwrite(0x0804, 0x10); // Guest SS
        vmwrite(0x0806, 0x10); // Guest DS
        vmwrite(0x4802, 0xFFFF_FFFF); // CS limit
        vmwrite(0x4816, 0xA09B);      // CS access rights (64-bit)
        vmwrite(0x4818, 0xC093);      // SS access rights
        vmwrite(0x481A, 0xC093);      // DS access rights
        vmwrite(0x681C, guest_stack);
        vmwrite(0x681E, vmx_guest_payload as *const () as u64);
        vmwrite(0x6820, 0x2);         // RFLAGS
        vmwrite(0x6822, 0xFFFF_FFFF_FFFF_FFFF); // VMCS link pointer

        // Estado do Host (retorna para vmx_exit_stub no VMExit)
        vmwrite(0x6C00, cr0);
        vmwrite(0x6C02, cr3);
        vmwrite(0x6C04, cr4);
        vmwrite(0x0C02, 0x08); // Host CS
        vmwrite(0x0C04, 0x10); // Host SS
        vmwrite(0x0C06, 0x10); // Host DS
        vmwrite(0x6C16, vmx_exit_stub as *const () as u64);

        // 5. Executa a MicroVM nativa direto no silício!
        vmx_launch_trampoline();

        let reason = vmread(0x4402) & 0xFFFF; // VM_EXIT_REASON
        asm!("vmxoff", options(nostack));

        VmxStatus::Launched { exit_reason: reason }
    }
}
