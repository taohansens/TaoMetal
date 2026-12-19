use crate::core::mem;
use core::arch::{asm, global_asm};

const IA32_FEATURE_CONTROL: u32 = 0x3A;
const IA32_EFER: u32 = 0xC000_0080;
const AMD_VM_CR: u32 = 0xC001_0114;
const AMD_VM_HSAVE_PA: u32 = 0xC001_0117;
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

#[inline]
fn has_svm() -> bool {
    let max_ext: u32;
    let ecx: u32;
    unsafe {
        asm!(
            "push rbx",
            "mov eax, 0x80000000",
            "cpuid",
            "pop rbx",
            out("eax") max_ext,
            out("ecx") _,
            out("edx") _,
            options(nomem, preserves_flags)
        );
        if max_ext < 0x8000_0001 {
            return false;
        }
        asm!(
            "push rbx",
            "mov eax, 0x80000001",
            "cpuid",
            "pop rbx",
            out("ecx") ecx,
            out("eax") _,
            out("edx") _,
            options(nomem, preserves_flags)
        );
    }
    (ecx & (1 << 2)) != 0
}

#[inline]
fn has_svm_npt() -> bool {
    let max_ext: u32;
    let edx: u32;
    unsafe {
        asm!(
            "push rbx",
            "mov eax, 0x80000000",
            "cpuid",
            "pop rbx",
            out("eax") max_ext,
            out("ecx") _,
            out("edx") _,
            options(nomem, preserves_flags)
        );
        if max_ext < 0x8000_000A {
            return false;
        }
        asm!(
            "push rbx",
            "mov eax, 0x8000000A",
            "cpuid",
            "pop rbx",
            out("edx") edx,
            out("eax") _,
            out("ecx") _,
            options(nomem, preserves_flags)
        );
    }
    (edx & 1) != 0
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
    fn svm_guest_payload();
    fn svm_run_trampoline(vmcb_phys: u64, host_vmcb_phys: u64);
}

global_asm!(
    r#"
    .global vmx_guest_payload
    vmx_guest_payload:
        // Roda dentro do VMX Non-Root Mode (MicroVM nativa no hardware Intel!)
        vmcall
        hlt

    .global svm_guest_payload
    svm_guest_payload:
        // Roda dentro do AMD-V Guest Mode com NPT (Nested Page Tables)!
        // Escreve assinatura mágica no GPA 0x4000_0000 (traduzido via N_CR3 para frame isolado)
        movabs rax, 0x40000000
        movabs rcx, 0x7A00BEEFCAFE0023
        mov [rax], rcx
        vmmcall
        hlt

    .global svm_run_trampoline
    svm_run_trampoline:
        // RDI = guest vmcb_phys, RSI = host_vmcb_phys
        push rbx
        push rbp
        push r12
        push r13
        push r14
        push r15
        // Salva estado extra do Host (TR, STAR, LSTAR, FMASK, FS/GS)
        mov rax, rsi
        vmsave rax
        // Executa a MicroVM
        mov rax, rdi
        vmload rax
        vmrun rax
        // Restaura estado extra do Host e reabilita GIF (stgi) para o teclado voltar a funcionar!
        mov rax, rsi
        vmload rax
        stgi
        pop r15
        pop r14
        pop r13
        pop r12
        pop rbp
        pop rbx
        ret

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
    Launched { vendor: &'static str, exit_reason: u64, npt_verified: bool },
}

unsafe fn build_npt_tables(guest_data_phys: u64) -> u64 {
    const NPT_P_RW_U: u64 = (1 << 0) | (1 << 1) | (1 << 2); // Present | Writable | User (obrigatório em NPT!)
    const NPT_HUGE_2M: u64 = 1 << 7;

    let npml4_phys = mem::alloc_frame().expect("Sem frame nPML4");
    let npdpt_phys = mem::alloc_frame().expect("Sem frame nPDPT");
    let npd0_phys = mem::alloc_frame().expect("Sem frame nPD0");
    let npd1_phys = mem::alloc_frame().expect("Sem frame nPD1");
    let npt1_phys = mem::alloc_frame().expect("Sem frame nPT1");

    let npml4 = npml4_phys as *mut u64;
    let npdpt = npdpt_phys as *mut u64;
    let npd0 = npd0_phys as *mut u64;
    let npd1 = npd1_phys as *mut u64;
    let npt1 = npt1_phys as *mut u64;

    *npml4.add(0) = npdpt_phys | NPT_P_RW_U;
    *npdpt.add(0) = npd0_phys | NPT_P_RW_U; // 0..1 GB
    *npdpt.add(1) = npd1_phys | NPT_P_RW_U; // 1..2 GB

    for i in 0..512u64 {
        *npd0.add(i as usize) = (i * 0x20_0000) | NPT_P_RW_U | NPT_HUGE_2M;
    }

    // Remapeia GPA 0x4000_0000 (1 GB) -> HPA guest_data_phys (frame isolado de 4 KB)
    *npd1.add(0) = npt1_phys | NPT_P_RW_U;
    *npt1.add(0) = guest_data_phys | NPT_P_RW_U;

    npml4_phys
}

unsafe fn launch_amd_svm() -> VmxStatus {
    let vm_cr = rdmsr(AMD_VM_CR);
    if (vm_cr & (1 << 4)) != 0 {
        return VmxStatus::BiosLocked; // SVMDIS=1 na BIOS/UEFI
    }

    let efer = rdmsr(IA32_EFER) | (1 << 12); // EFER.SVME = 1
    wrmsr(IA32_EFER, efer);

    let hsave_phys = mem::alloc_frame().expect("Sem frame HSAVE");
    wrmsr(AMD_VM_HSAVE_PA, hsave_phys);

    let vmcb = mem::alloc_frame().expect("Sem frame VMCB");
    let host_vmcb = mem::alloc_frame().expect("Sem frame Host VMCB");
    let guest_stack = mem::alloc_frame().expect("Sem frame Guest Stack") + 4096;
    let guest_data_phys = mem::alloc_frame().expect("Sem frame Guest NPT Data");
    core::ptr::write_volatile(guest_data_phys as *mut u64, 0);

    let use_npt = has_svm_npt();
    if use_npt {
        let n_cr3 = build_npt_tables(guest_data_phys);
        *((vmcb + 0x090) as *mut u64) = 1;     // NP_ENABLE = 1
        *((vmcb + 0x0B0) as *mut u64) = n_cr3; // N_CR3
        *((vmcb + 0x5E8) as *mut u64) = 0x0007_0406_0007_0406; // G_PAT padrão
    }

    // Control Area: Intercepta VMRUN + VMMCALL (offset 0x010), ASID=1 (offset 0x058)
    *((vmcb + 0x010) as *mut u32) = 0x3;
    *((vmcb + 0x058) as *mut u32) = 1;

    let mut cr0: u64;
    let mut cr3: u64;
    let mut cr4: u64;
    asm!("mov {}, cr0", out(reg) cr0, options(nomem, nostack));
    asm!("mov {}, cr3", out(reg) cr3, options(nomem, nostack));
    asm!("mov {}, cr4", out(reg) cr4, options(nomem, nostack));

    // State Save Area (0x400..)
    let write_seg = |off: u64, sel: u16, attr: u16| {
        *((vmcb + off) as *mut u16) = sel;
        *((vmcb + off + 2) as *mut u16) = attr;
        *((vmcb + off + 4) as *mut u32) = 0xFFFF_FFFF;
        *((vmcb + off + 8) as *mut u64) = 0;
    };
    write_seg(0x400, 0x10, 0x0093); // ES
    write_seg(0x410, 0x08, 0x029B); // CS (64-bit)
    write_seg(0x420, 0x10, 0x0093); // SS
    write_seg(0x430, 0x10, 0x0093); // DS

    *((vmcb + 0x4D0) as *mut u64) = efer;
    *((vmcb + 0x548) as *mut u64) = cr4;
    *((vmcb + 0x550) as *mut u64) = cr3;
    *((vmcb + 0x558) as *mut u64) = cr0;
    *((vmcb + 0x570) as *mut u64) = 0x2;
    *((vmcb + 0x578) as *mut u64) = svm_guest_payload as *const () as u64;
    *((vmcb + 0x5D8) as *mut u64) = guest_stack;

    svm_run_trampoline(vmcb, host_vmcb);

    let exit_code = *((vmcb + 0x070) as *const u64);
    let npt_verified = use_npt
        && core::ptr::read_volatile(guest_data_phys as *const u64) == 0x7A00_BEEF_CAFE_0023;
    VmxStatus::Launched {
        vendor: "AMD-V SVM+NPT",
        exit_reason: exit_code,
        npt_verified,
    }
}

/// Inicializa o Hypervisor Bare-Metal nativo (Intel VT-x ou AMD-V SVM):
/// Executa uma MicroVM nativa direto no silício e captura o VMExit (VMCALL/VMMCALL).
pub fn probe_and_launch_vm() -> VmxStatus {
    if has_svm() {
        return unsafe { launch_amd_svm() };
    }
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

        VmxStatus::Launched {
            vendor: "INTEL VT-X",
            exit_reason: reason,
            npt_verified: false,
        }
    }
}
