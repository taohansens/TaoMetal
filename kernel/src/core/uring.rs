#![allow(dead_code)]

use crate::drivers::fb; 
use crate::core::mem; 
use crate::net::stack as net; 
use crate::arch::{paging, security, tsc}; 
use core::arch::{asm, global_asm};
use core::fmt::Write;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

const IA32_EFER: u32 = 0xC000_0080;
const IA32_STAR: u32 = 0xC000_0081;
const IA32_LSTAR: u32 = 0xC000_0082;
const IA32_FMASK: u32 = 0xC000_0084;

pub const USER_CODE_VADDR: u64 = 0x10_0000_0000;
pub const USER_DATA_VADDR: u64 = 0x10_0000_1000;
pub const USER_STACK_TOP: u64 = 0x10_0000_4000;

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

#[repr(C, align(16))]
struct AlignedStack([u8; 16384]);

#[no_mangle]
static mut KERNEL_SYSCALL_STACK: AlignedStack = AlignedStack([0; 16384]);
#[no_mangle]
static mut USER_RSP_SAVED: u64 = 0;
#[no_mangle]
static mut SHELL_SAVED_RSP: u64 = 0;
static mut RING_PHYS_ADDR: u64 = 0;
static SQPOLL_ACTIVE: AtomicBool = AtomicBool::new(false);

static mut LAST_EXIT_CODE: u64 = 0;
static mut LAST_FAULT_VEC: u64 = 0;
static mut LAST_FAULT_RIP: u64 = 0;
static mut FAULT_OCCURRED: bool = false;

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
    fn ring3_safe_start();
    fn ring3_safe_end();
    fn ring3_fault_start();
    fn ring3_fault_end();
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
        push r8
        push r9
        push r10
        push rdi
        push rsi
        push rdx
        sub rsp, 8

        // Converte ABI: rax=num, rdi=arg1, rsi=arg2 -> rdi=num, rsi=arg1, rdx=arg2
        mov rdx, rsi
        mov rsi, rdi
        mov rdi, rax
        call tao_metal_syscall

        add rsp, 8
        pop rdx
        pop rsi
        pop rdi
        pop r10
        pop r9
        pop r8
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

    // Payload seguro Ring 3: chama sys_write(ptr, len) e sys_exit(42)
    .global ring3_safe_start
    ring3_safe_start:
        lea rdi, [rip + 1f]
        mov rsi, 36
        mov rax, 1          // SYS_WRITE
        syscall

        mov rax, 60         // SYS_EXIT
        mov rdi, 42
        syscall
    1:
        .ascii "[RING 3] OLA ISOLADO DO USER-SPACE!\n"
    .global ring3_safe_end
    ring3_safe_end:

    // Payload malicioso Ring 3: tenta executar `cli` (proibido em Ring 3 -> #GP)
    .global ring3_fault_start
    ring3_fault_start:
        cli
        mov rax, 60
        xor rdi, rdi
        syscall
    .global ring3_fault_end
    ring3_fault_end:
    "#
);

/// Valida ponteiros vindos de Ring 3 para impedir vazamento de memória do Kernel.
pub fn is_valid_user_range(ptr: u64, len: u64) -> bool {
    if len == 0 || len > 4096 {
        return false;
    }
    let end = match ptr.checked_add(len) {
        Some(e) => e,
        None => return false,
    };
    ptr >= USER_CODE_VADDR && end <= USER_STACK_TOP
}

#[no_mangle]
pub extern "C" fn tao_metal_syscall(num: u64, arg1: u64, arg2: u64) -> u64 {
    match num {
        // SYS_WRITE(user_ptr, len)
        1 => {
            if !is_valid_user_range(arg1, arg2) {
                return u64::MAX;
            }
            let n = (arg2 as usize).min(256);
            let mut kbuf = [0u8; 256];
            unsafe {
                security::begin_user_access();
                core::ptr::copy_nonoverlapping(arg1 as *const u8, kbuf.as_mut_ptr(), n);
                security::end_user_access();
            }
            if let Ok(s) = core::str::from_utf8(&kbuf[..n]) {
                serial_println!("[Ring3 stdout] {}", s.trim_end());
                fb::with_console(|c| {
                    c.set_fg(0x0038BDF8);
                    let _ = write!(c, "{}", s);
                });
                n as u64
            } else {
                u64::MAX
            }
        }
        // SYS_TIME_US()
        2 => tsc::cycles_to_us(tsc::read_tsc()),
        // SYS_TCP_ACCEPT_HTTP(user_buf, max_len) -> bytes recebidos (0 = sair)
        10 => {
            let max_len = arg2.min(512);
            if !is_valid_user_range(arg1, max_len) {
                return 0;
            }
            let mut kbuf = [0u8; 512];
            unsafe { asm!("sti"); }
            let n = net::tcp_accept_payload(&mut kbuf[..max_len as usize]);
            unsafe { asm!("cli"); }
            if n > 0 {
                unsafe {
                    security::begin_user_access();
                    core::ptr::copy_nonoverlapping(kbuf.as_ptr(), arg1 as *mut u8, n);
                    security::end_user_access();
                }
            }
            n as u64
        }
        // SYS_TCP_REPLY_HTTP(user_buf, len)
        11 => {
            if !is_valid_user_range(arg1, arg2) {
                return u64::MAX;
            }
            let n = (arg2 as usize).min(512);
            let mut kbuf = [0u8; 512];
            unsafe {
                security::begin_user_access();
                core::ptr::copy_nonoverlapping(arg1 as *const u8, kbuf.as_mut_ptr(), n);
                security::end_user_access();
            }
            if net::tcp_reply_and_close(&kbuf[..n]) { n as u64 } else { u64::MAX }
        }
        // SYS_RANDOM() -> 64 bits de entropia de hardware (RDRAND)
        12 => crate::arch::entropy::random_u64(),
        // SYS_EXIT(code)
        60 => unsafe {
            if crate::core::sched::is_active() {
                crate::core::sched::on_task_exit();
            }
            *core::ptr::addr_of_mut!(LAST_EXIT_CODE) = arg1;
            *core::ptr::addr_of_mut!(FAULT_OCCURRED) = false;
            metal_return_to_shell()
        },
        _ => u64::MAX,
    }
}

/// Chamado por `idt.rs` quando uma exceção (#GP, #PF, #UD, #DE) ocorre em Ring 3:
/// mata apenas o processo faltoso e devolve o controle intacto ao Kernel Shell.
pub fn abort_user_process(vector: u64, rip: u64) -> ! {
    unsafe {
        if crate::core::sched::is_active() {
            crate::core::sched::on_task_exit();
        }
        *core::ptr::addr_of_mut!(FAULT_OCCURRED) = true;
        *core::ptr::addr_of_mut!(LAST_FAULT_VEC) = vector;
        *core::ptr::addr_of_mut!(LAST_FAULT_RIP) = rip;
        metal_return_to_shell()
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

pub enum UserRunOutcome {
    Exited(u64),
    Faulted { vector: u64, rip: u64 },
}

/// Executa um binário em Ring 3 isolado em sua própria janela de paginação (`0x10_0000_0000`).
pub fn run_user_code(code: &[u8]) -> Result<UserRunOutcome, &'static str> {
    if code.is_empty() || code.len() > 4096 {
        return Err("Binario Ring 3 excede 4KB");
    }
    unsafe {
        let code_phys = mem::alloc_frame().ok_or("Sem frame code")?;
        let data_phys = mem::alloc_frame().ok_or("Sem frame data")?;
        let stack_phys = mem::alloc_frame().ok_or("Sem frame stack")?;

        core::ptr::write_bytes(code_phys as *mut u8, 0, 4096);
        core::ptr::write_bytes(data_phys as *mut u8, 0, 4096);
        core::ptr::write_bytes(stack_phys as *mut u8, 0, 4096);
        core::ptr::copy_nonoverlapping(code.as_ptr(), code_phys as *mut u8, code.len());

        paging::map_user_sandbox(code_phys, data_phys, stack_phys);
        *core::ptr::addr_of_mut!(RING_PHYS_ADDR) = data_phys;
        *core::ptr::addr_of_mut!(FAULT_OCCURRED) = false;

        enter_ring3_and_save(USER_CODE_VADDR, USER_STACK_TOP);

        mem::free_frame(code_phys);
        mem::free_frame(data_phys);
        mem::free_frame(stack_phys);

        if *core::ptr::addr_of!(FAULT_OCCURRED) {
            Ok(UserRunOutcome::Faulted {
                vector: *core::ptr::addr_of!(LAST_FAULT_VEC),
                rip: *core::ptr::addr_of!(LAST_FAULT_RIP),
            })
        } else {
            Ok(UserRunOutcome::Exited(*core::ptr::addr_of!(LAST_EXIT_CODE)))
        }
    }
}

pub fn run_builtin_sandbox(trigger_fault: bool) -> Result<UserRunOutcome, &'static str> {
    let (start, end) = if trigger_fault {
        (ring3_fault_start as *const () as usize, ring3_fault_end as *const () as usize)
    } else {
        (ring3_safe_start as *const () as usize, ring3_safe_end as *const () as usize)
    };
    let slice = unsafe { core::slice::from_raw_parts(start as *const u8, end - start) };
    run_user_code(slice)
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
