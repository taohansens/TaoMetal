#![allow(dead_code)]

use core::arch::{asm, global_asm};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

const IA32_EFER: u32 = 0xC000_0080;
const IA32_STAR: u32 = 0xC000_0081;
const IA32_LSTAR: u32 = 0xC000_0082;
const IA32_FMASK: u32 = 0xC000_0084;

const RING_CAP: usize = 64;

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct SqEntry {
    pub op: u32,
    pub arg: u64,
}

#[repr(C)]
pub struct TaoRing {
    pub sq_head: AtomicU32,
    pub sq_tail: AtomicU32,
    pub cq_head: AtomicU32,
    pub cq_tail: AtomicU32,
    pub sq: [SqEntry; RING_CAP],
    pub cq_sum: u64,
}

#[no_mangle]
static mut KERNEL_SYSCALL_STACK: [u8; 16384] = [0; 16384];
#[no_mangle]
static mut USER_RSP_SAVED: u64 = 0;
#[no_mangle]
static mut SHELL_SAVED_RSP: u64 = 0;
static mut RING_PHYS_ADDR: u64 = 0;
static SQPOLL_ACTIVE: AtomicBool = AtomicBool::new(false);

unsafe fn rdmsr(msr: u32) -> u64 {
    let lo: u32;
    let hi: u32;
    asm!("rdmsr", in("ecx") msr, out("eax") lo, out("edx") hi, options(nomem, nostack));
    ((hi as u64) << 32) | (lo as u64)
}

unsafe fn wrmsr(msr: u32, val: u64) {
    asm!(
        "wrmsr",
        in("ecx") msr,
        in("eax") (val as u32),
        in("edx") ((val >> 32) as u32),
        options(nomem, nostack)
    );
}

extern "C" {
    fn metal_syscall_entry();
    fn enter_ring3_and_save(entry_rip: u64, user_rsp: u64);
    fn metal_return_to_shell() -> !;
}

global_asm!(
    r#"
    .global metal_syscall_entry
    metal_syscall_entry:
        mov [rip + USER_RSP_SAVED], rsp
        lea rsp, [rip + KERNEL_SYSCALL_STACK + 16384]

        push qword ptr [rip + USER_RSP_SAVED]
        push rcx
        push r11
        push rbx
        push rbp
        push r12
        push r13
        push r14
        push r15
        push rdi
        push rsi
        push rdx

        mov rsi, rdi
        mov rdi, rax
        call tao_metal_syscall

        pop rdx
        pop rsi
        pop rdi
        pop r15
        pop r14
        pop r13
        pop r12
        pop rbp
        pop rbx
        pop r11
        pop rcx
        pop rsp
        sysretq

    .global enter_ring3_and_save
    enter_ring3_and_save:
        push rbx
        push rbp
        push r12
        push r13
        push r14
        push r15
        mov [rip + SHELL_SAVED_RSP], rsp

        push 0x1B
        push rsi
        push 0x202
        push 0x23
        push rdi
        iretq

    .global metal_return_to_shell
    metal_return_to_shell:
        mov rsp, [rip + SHELL_SAVED_RSP]
        pop r15
        pop r14
        pop r13
        pop r12
        pop rbp
        pop rbx
        sti
        ret
    "#
);

#[no_mangle]
pub extern "C" fn tao_metal_syscall(num: u64, _arg1: u64) -> u64 {
    match num {
        60 => unsafe { metal_return_to_shell() },
        _ => u64::MAX,
    }
}

/// Configura os MSRs de `syscall`/`sysretq` no boot para suporte nativo a Ring 3.
pub fn init_syscalls() {
    unsafe {
        let efer = rdmsr(IA32_EFER);
        wrmsr(IA32_EFER, efer | 1);
        wrmsr(IA32_STAR, (0x13u64 << 48) | (0x08u64 << 32));
        wrmsr(IA32_LSTAR, metal_syscall_entry as *const () as u64);
        wrmsr(IA32_FMASK, 0x200);
    }
}

/// Loop SQPOLL executado pelo Core 1 dedicado quando ativo: consome requisições sem syscalls.
pub fn sqpoll_service_poll(apic_id: usize) {
    if apic_id != 1 || !SQPOLL_ACTIVE.load(Ordering::Acquire) {
        return;
    }
    unsafe {
        let ring_addr = *core::ptr::addr_of!(RING_PHYS_ADDR);
        if ring_addr == 0 {
            return;
        }
        let ring = &mut *(ring_addr as *mut TaoRing);
        while SQPOLL_ACTIVE.load(Ordering::Acquire) {
            let mut head = ring.sq_head.load(Ordering::Relaxed);
            let tail = ring.sq_tail.load(Ordering::Acquire);
            if head != tail {
                while head != tail {
                    let entry = ring.sq[(head as usize) % RING_CAP];
                    if entry.op == 2 {
                        ring.cq_sum = ring
                            .cq_sum
                            .wrapping_add(entry.arg.wrapping_mul(6364136223846793005));
                    }
                    head = head.wrapping_add(1);
                }
                ring.sq_head.store(head, Ordering::Release);
                ring.cq_tail.store(head, Ordering::Release);
            } else {
                core::hint::spin_loop();
            }
        }
    }
}
