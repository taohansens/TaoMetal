use crate::{mem, paging, tsc};
use core::arch::{asm, global_asm};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

const IA32_EFER: u32 = 0xC000_0080;
const IA32_STAR: u32 = 0xC000_0081;
const IA32_LSTAR: u32 = 0xC000_0082;
const IA32_FMASK: u32 = 0xC000_0084;

pub const USER_CODE_VADDR: u64 = 0x10_0000_0000;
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
    pub sqpoll_cycles: u64,
}

#[no_mangle]
static mut KERNEL_SYSCALL_STACK: [u8; 16384] = [0; 16384];
#[no_mangle]
static mut USER_RSP_SAVED: u64 = 0;
#[no_mangle]
static mut SHELL_SAVED_RSP: u64 = 0;
static mut RING_PHYS_ADDR: u64 = 0;
static mut SANDBOX_READY: bool = false;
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
    fn user_uring_bench_start();
    fn user_uring_bench_end();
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

        // Converte: rax=num, rdi=arg1 -> rdi=num, rsi=arg1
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
        // Salva registradores callee-saved do Kernel + RSP para retornar ao Shell no sys_exit!
        push rbx
        push rbp
        push r12
        push r13
        push r14
        push r15
        mov [rip + SHELL_SAVED_RSP], rsp

        push 0x1B       // User SS (0x18 | RPL 3)
        push rsi        // User RSP
        push 0x202      // RFLAGS (IF=1)
        push 0x23       // User CS (0x20 | RPL 3)
        push rdi        // User RIP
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

    // Código executado 100% em Ring 3 (User-Space) em 0x10_0000_0000!
    // Submete 1000 operações via memória compartilhada (TaoRing SQPOLL) com ZERO syscalls!
    .global user_uring_bench_start
    user_uring_bench_start:
        movabs rbx, 0x1000001000
        rdtsc
        shl rdx, 32
        or rax, rdx
        mov r12, rax        // t0

        mov r13, 1000
    1:
        // Backpressure: aguarda se a fila de 64 slots estiver cheia
        mov eax, [rbx + 4]  // sq_tail
        sub eax, [rbx + 0]  // sq_head
        cmp eax, 64
        jb 2f
        pause
        jmp 1b
    2:
        mov ecx, [rbx + 4]
        and ecx, 63
        shl rcx, 4
        mov dword ptr [rbx + 16 + rcx], 2
        mov [rbx + 16 + rcx + 8], r13
        inc dword ptr [rbx + 4] // Core 1 vê e processa sem nenhuma syscall!
        dec r13
        jnz 1b

        // Aguarda Core 1 concluir o último item (cq_tail == sq_tail)
    3:
        mov eax, [rbx + 12] // cq_tail
        cmp eax, [rbx + 4]  // sq_tail
        je 4f
        pause
        jmp 3b
    4:
        rdtsc
        shl rdx, 32
        or rax, rdx
        sub rax, r12
        mov [rbx + 1048], rax // grava sqpoll_cycles (offset 1048)

        // Encerra o processo Ring 3 voltando ao Kernel Shell!
        mov rax, 60
        xor rdi, rdi
        syscall
    .global user_uring_bench_end
    user_uring_bench_end:
    "#
);

extern "C" {
    fn metal_return_to_shell() -> !;
}

#[no_mangle]
pub extern "C" fn tao_metal_syscall(num: u64, _arg1: u64) -> u64 {
    match num {
        // Syscall 60: Encerra o sandbox Ring 3 e retorna ao Shell do Kernel
        60 => unsafe { metal_return_to_shell() },
        _ => u64::MAX,
    }
}

pub struct Ring3SqpollResult {
    pub sqpoll_us: u64,
    pub cq_sum: u64,
}

/// Loop de serviço executado exclusivamente pelo Core 1 dedicado quando SQPOLL_ACTIVE=true.
/// Processa requisições do Ring 3 direto da memória compartilhada com ZERO syscalls!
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

pub fn run_ring3_sqpoll() -> Ring3SqpollResult {
    unsafe {
        if !*core::ptr::addr_of!(SANDBOX_READY) {
            // Configura MSRs de syscall/sysretq
            let efer = rdmsr(IA32_EFER);
            wrmsr(IA32_EFER, efer | 1); // SCE = 1
            wrmsr(IA32_STAR, (0x13u64 << 48) | (0x08u64 << 32));
            wrmsr(IA32_LSTAR, metal_syscall_entry as *const () as u64);
            wrmsr(IA32_FMASK, 0x200);

            let code_phys = mem::alloc_frame().expect("Sem frame User Code");
            let ring_phys = mem::alloc_frame().expect("Sem frame TaoRing");
            let stack_phys = mem::alloc_frame().expect("Sem frame User Stack");

            let code_len = (user_uring_bench_end as *const () as usize)
                - (user_uring_bench_start as *const () as usize);
            core::ptr::copy_nonoverlapping(
                user_uring_bench_start as *const u8,
                code_phys as *mut u8,
                code_len,
            );

            paging::map_user_sandbox(code_phys, ring_phys, stack_phys);
            *core::ptr::addr_of_mut!(RING_PHYS_ADDR) = ring_phys;
            *core::ptr::addr_of_mut!(SANDBOX_READY) = true;
        }

        let ring_ptr = *core::ptr::addr_of!(RING_PHYS_ADDR) as *mut TaoRing;
        core::ptr::write_bytes(ring_ptr, 0, 1);

        // Acorda Core 1 como motor dedicado SQPOLL (Zero-Syscall)
        SQPOLL_ACTIVE.store(true, Ordering::Release);
        crate::apic::wake_all_aps();

        // Executa o código em Ring 3 (0x10_0000_0000) e retorna aqui quando ele chamar sys_exit(60)!
        enter_ring3_and_save(USER_CODE_VADDR, USER_STACK_TOP);

        SQPOLL_ACTIVE.store(false, Ordering::Release);

        let ring = &*ring_ptr;
        Ring3SqpollResult {
            sqpoll_us: tsc::cycles_to_us(ring.sqpoll_cycles),
            cq_sum: ring.cq_sum,
        }
    }
}
