#![allow(dead_code)]

use crate::arch::apic; 
use crate::core::mem; 
use crate::arch::paging; 
use crate::core::uring; 
use core::arch::{asm, global_asm};
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const MAX_TASKS: usize = 2;

#[repr(C)]
#[derive(Copy, Clone, Default)]
struct TaskFrame {
    r15: u64,
    r14: u64,
    r13: u64,
    r12: u64,
    r11: u64,
    r10: u64,
    r9: u64,
    r8: u64,
    rbp: u64,
    rdi: u64,
    rsi: u64,
    rdx: u64,
    rcx: u64,
    rbx: u64,
    rax: u64,
    rip: u64,
    cs: u64,
    rflags: u64,
    rsp: u64,
    ss: u64,
}

#[derive(Copy, Clone)]
struct UserTask {
    cr3: u64,
    saved_rsp: u64,
    alive: bool,
}

impl UserTask {
    const fn empty() -> Self {
        Self {
            cr3: 0,
            saved_rsp: 0,
            alive: false,
        }
    }
}

static SCHED_ACTIVE: AtomicBool = AtomicBool::new(false);
static CURRENT_TASK: AtomicUsize = AtomicUsize::new(0);
static TOTAL_SWITCHES: AtomicUsize = AtomicUsize::new(0);
static mut TASKS: [UserTask; MAX_TASKS] = [UserTask::empty(); MAX_TASKS];
#[no_mangle]
static mut SCHED_SHELL_RSP: u64 = 0;

extern "C" {
    fn sched_launch_first(cr3: u64, task_rsp: u64);
    fn sched_resume_frame(task_rsp: u64) -> !;
    fn sched_return_to_shell() -> !;
    fn mt_task0_start();
    fn mt_task0_end();
    fn mt_task1_start();
    fn mt_task1_end();
}

global_asm!(
    r#"
    .global sched_launch_first
    sched_launch_first:
        push rbx
        push rbp
        push r12
        push r13
        push r14
        push r15
        mov [rip + SCHED_SHELL_RSP], rsp
        mov cr3, rdi
        mov rsp, rsi
        jmp sched_pop_and_iret

    .global sched_resume_frame
    sched_resume_frame:
        mov rsp, rdi
    sched_pop_and_iret:
        pop r15
        pop r14
        pop r13
        pop r12
        pop r11
        pop r10
        pop r9
        pop r8
        pop rbp
        pop rdi
        pop rsi
        pop rdx
        pop rcx
        pop rbx
        pop rax
        iretq

    .global sched_return_to_shell
    sched_return_to_shell:
        mov rsp, [rip + SCHED_SHELL_RSP]
        pop r15
        pop r14
        pop r13
        pop r12
        pop rbp
        pop rbx
        sti
        ret

    .global mt_task0_start
    mt_task0_start:
        mov r12, 3
    1:
        mov rcx, 8000000
    2:
        pause
        dec rcx
        jnz 2b
        lea rdi, [rip + 3f]
        mov rsi, 23
        mov rax, 1
        syscall
        dec r12
        jnz 1b
        mov rax, 60
        xor rdi, rdi
        syscall
    3:
        .ascii "[TASK 0] RING3 PREEMPT\n"
    .global mt_task0_end
    mt_task0_end:

    .global mt_task1_start
    mt_task1_start:
        mov r12, 3
    1:
        mov rcx, 8000000
    2:
        pause
        dec rcx
        jnz 2b
        lea rdi, [rip + 3f]
        mov rsi, 23
        mov rax, 1
        syscall
        dec r12
        jnz 1b
        mov rax, 60
        xor rdi, rdi
        syscall
    3:
        .ascii "[TASK 1] RING3 PREEMPT\n"
    .global mt_task1_end
    mt_task1_end:
    "#
);

pub fn is_active() -> bool {
    SCHED_ACTIVE.load(Ordering::Acquire)
}

/// Chamado pelo LAPIC Timer (`irq_stub_0`) para alternar processos Ring 3 preemptivamente.
pub fn on_timer_tick(current_rsp: u64) -> u64 {
    if !SCHED_ACTIVE.load(Ordering::Acquire) {
        return current_rsp;
    }
    unsafe {
        let cur = CURRENT_TASK.load(Ordering::Relaxed);
        let tasks = &mut *core::ptr::addr_of_mut!(TASKS);
        tasks[cur].saved_rsp = current_rsp;

        let next = (cur + 1) % MAX_TASKS;
        if next != cur && tasks[next].alive {
            CURRENT_TASK.store(next, Ordering::Relaxed);
            TOTAL_SWITCHES.fetch_add(1, Ordering::Relaxed);
            asm!("mov cr3, {}", in(reg) tasks[next].cr3, options(nostack));
            apic::schedule_oneshot_timer(30_000);
            return tasks[next].saved_rsp;
        }
        apic::schedule_oneshot_timer(30_000);
        current_rsp
    }
}

/// Chamado por `SYS_EXIT` quando o escalonador preemptivo está ativo.
pub fn on_task_exit() -> ! {
    unsafe {
        let cur = CURRENT_TASK.load(Ordering::Relaxed);
        let tasks = &mut *core::ptr::addr_of_mut!(TASKS);
        tasks[cur].alive = false;

        let next = (cur + 1) % MAX_TASKS;
        if tasks[next].alive {
            CURRENT_TASK.store(next, Ordering::Relaxed);
            TOTAL_SWITCHES.fetch_add(1, Ordering::Relaxed);
            asm!("mov cr3, {}", in(reg) tasks[next].cr3, options(nostack));
            apic::schedule_oneshot_timer(30_000);
            sched_resume_frame(tasks[next].saved_rsp);
        }

        // Todos os processos encerraram: restaura CR3 do Kernel e volta ao Shell Tickless!
        SCHED_ACTIVE.store(false, Ordering::Release);
        asm!("mov cr3, {}", in(reg) paging::kernel_pml4(), options(nostack));
        apic::init_tickless_timer();
        sched_return_to_shell();
    }
}

unsafe fn spawn_builtin(slot: usize, start: *const u8, len: usize) {
    let code_phys = mem::alloc_frame().expect("Sem frame task code");
    let data_phys = mem::alloc_frame().expect("Sem frame task data");
    let stack_phys = mem::alloc_frame().expect("Sem frame task stack");
    let kstack_phys = mem::alloc_frame().expect("Sem frame task kstack");

    core::ptr::write_bytes(code_phys as *mut u8, 0, 4096);
    core::ptr::write_bytes(data_phys as *mut u8, 0, 4096);
    core::ptr::write_bytes(stack_phys as *mut u8, 0, 4096);
    core::ptr::write_bytes(kstack_phys as *mut u8, 0, 4096);
    core::ptr::copy_nonoverlapping(start, code_phys as *mut u8, len);

    let cr3 = paging::create_user_pml4(code_phys, data_phys, stack_phys);
    let frame_ptr = (kstack_phys + 4096 - core::mem::size_of::<TaskFrame>() as u64) as *mut TaskFrame;
    core::ptr::write_volatile(
        frame_ptr,
        TaskFrame {
            rip: uring::USER_CODE_VADDR,
            cs: 0x23,
            rflags: 0x202,
            rsp: uring::USER_STACK_TOP,
            ss: 0x1B,
            ..Default::default()
        },
    );

    let tasks = &mut *core::ptr::addr_of_mut!(TASKS);
    tasks[slot] = UserTask {
        cr3,
        saved_rsp: frame_ptr as u64,
        alive: true,
    };
}

/// Executa 2 processos Ring 3 isolados (`CR3` próprio) alternados pelo LAPIC Timer.
pub fn run_preemptive_multitask() -> usize {
    unsafe {
        let len0 = (mt_task0_end as *const () as usize) - (mt_task0_start as *const () as usize);
        let len1 = (mt_task1_end as *const () as usize) - (mt_task1_start as *const () as usize);
        spawn_builtin(0, mt_task0_start as *const u8, len0);
        spawn_builtin(1, mt_task1_start as *const u8, len1);

        TOTAL_SWITCHES.store(0, Ordering::Release);
        CURRENT_TASK.store(0, Ordering::Release);
        SCHED_ACTIVE.store(true, Ordering::Release);

        let t0_cr3 = (*core::ptr::addr_of!(TASKS))[0].cr3;
        let t0_rsp = (*core::ptr::addr_of!(TASKS))[0].saved_rsp;
        apic::schedule_oneshot_timer(30_000);
        sched_launch_first(t0_cr3, t0_rsp);

        TOTAL_SWITCHES.load(Ordering::Acquire)
    }
}
