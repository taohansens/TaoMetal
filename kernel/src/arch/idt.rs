use core::arch::{asm, global_asm};

#[repr(C, packed)]
#[derive(Copy, Clone)]
struct IdtEntry {
    offset_low: u16,
    selector: u16,
    ist: u8,
    type_attr: u8,
    offset_mid: u16,
    offset_high: u32,
    zero: u32,
}

impl IdtEntry {
    const fn missing() -> Self {
        Self {
            offset_low: 0,
            selector: 0,
            ist: 0,
            type_attr: 0,
            offset_mid: 0,
            offset_high: 0,
            zero: 0,
        }
    }

    fn set_handler(&mut self, handler_addr: u64) {
        self.offset_low = (handler_addr & 0xFFFF) as u16;
        self.selector = 0x08;
        self.ist = 0;
        self.type_attr = 0x8E;
        self.offset_mid = ((handler_addr >> 16) & 0xFFFF) as u16;
        self.offset_high = ((handler_addr >> 32) & 0xFFFF_FFFF) as u32;
        self.zero = 0;
    }
}

#[repr(C, packed)]
struct IdtDescriptor {
    limit: u16,
    base: u64,
}

#[repr(C)]
pub struct ExceptionFrame {
    pub vector: u64,
    pub error_code: u64,
    pub rip: u64,
    pub cs: u64,
    pub rflags: u64,
    pub rsp: u64,
    pub ss: u64,
}

static mut IDT: [IdtEntry; 256] = [IdtEntry::missing(); 256];

extern "C" {
    fn isr_stub_0();
    fn isr_stub_2();
    fn isr_stub_6();
    fn isr_stub_8();
    fn isr_stub_13();
    fn isr_stub_14();
    fn irq_stub_0();
    fn irq_stub_1();
    fn irq_stub_wake();
}

global_asm!(
    r#"
    .global isr_stub_0
    isr_stub_0:
        push 0
        push 0
        jmp isr_common

    .global isr_stub_2
    isr_stub_2:
        push rax
        push rcx
        push rdx
        push rsi
        push rdi
        push r8
        push r9
        push r10
        push r11
        push rbx
        lea rdi, [rsp + 80] // Ponteiro para o frame de hardware [RIP, CS, RFLAGS, RSP, SS]
        mov rbx, rsp
        and rsp, -16
        call tao_metal_nmi_handler
        mov rsp, rbx
        pop rbx
        pop r11
        pop r10
        pop r9
        pop r8
        pop rdi
        pop rsi
        pop rdx
        pop rcx
        pop rax
        iretq

    .global isr_stub_6
    isr_stub_6:
        push 0
        push 6
        jmp isr_common

    .global isr_stub_8
    isr_stub_8:
        push 8
        jmp isr_common

    .global isr_stub_13
    isr_stub_13:
        push 13
        jmp isr_common

    .global isr_stub_14
    isr_stub_14:
        push rax
        push rcx
        push rdx
        push rsi
        push rdi
        push r8
        push r9
        push r10
        push r11
        push rbx
        mov rdi, cr2
        mov rbx, rsp
        and rsp, -16
        call tao_metal_try_cow_pf
        mov rsp, rbx
        test al, al
        jnz 2f
        pop rbx
        pop r11
        pop r10
        pop r9
        pop r8
        pop rdi
        pop rsi
        pop rdx
        pop rcx
        pop rax
        push 14
        jmp isr_common
    2:
        pop rbx
        pop r11
        pop r10
        pop r9
        pop r8
        pop rdi
        pop rsi
        pop rdx
        pop rcx
        pop rax
        add rsp, 8
        iretq

    isr_common:
        mov rdi, rsp
        and rsp, -16
        call tao_metal_exception_handler
    1:
        hlt
        jmp 1b

    .global irq_stub_0
    irq_stub_0:
        push rax
        push rbx
        push rcx
        push rdx
        push rsi
        push rdi
        push rbp
        push r8
        push r9
        push r10
        push r11
        push r12
        push r13
        push r14
        push r15
        mov rdi, rsp
        call tao_metal_lapic_timer_schedule
        mov rsp, rax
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

    .global irq_stub_1
    irq_stub_1:
        push rax
        push rcx
        push rdx
        push rsi
        push rdi
        push r8
        push r9
        push r10
        push r11
        push rbx
        mov rbx, rsp
        and rsp, -16
        call tao_metal_irq1_handler
        mov rsp, rbx
        pop rbx
        pop r11
        pop r10
        pop r9
        pop r8
        pop rdi
        pop rsi
        pop rdx
        pop rcx
        pop rax
        iretq

    .global irq_stub_wake
    irq_stub_wake:
        push rax
        push rcx
        push rdx
        push rsi
        push rdi
        push r8
        push r9
        push r10
        push r11
        push rbx
        mov rbx, rsp
        and rsp, -16
        call tao_metal_wake_ipi_handler
        mov rsp, rbx
        pop rbx
        pop r11
        pop r10
        pop r9
        pop r8
        pop rdi
        pop rsi
        pop rdx
        pop rcx
        pop rax
        iretq
    "#
);

#[repr(C)]
pub struct NmiHardwareFrame {
    pub rip: u64,
    pub cs: u64,
    pub rflags: u64,
    pub rsp: u64,
    pub ss: u64,
}

#[no_mangle]
pub extern "C" fn tao_metal_nmi_handler(frame: &mut NmiHardwareFrame) {
    crate::core::watchdog::on_nmi(frame);
}

#[no_mangle]
pub extern "C" fn tao_metal_lapic_timer_schedule(current_rsp: u64) -> u64 {
    crate::core::workqueue::on_lapic_tick();
    let next_rsp = crate::core::sched::on_timer_tick(current_rsp);
    unsafe { crate::arch::apic::send_eoi(); }
    next_rsp
}

#[no_mangle]
pub extern "C" fn tao_metal_irq1_handler() {
    crate::drivers::keyboard::on_irq1();
}

#[no_mangle]
pub extern "C" fn tao_metal_wake_ipi_handler() {
    unsafe { crate::arch::apic::send_eoi(); }
}

#[no_mangle]
pub extern "C" fn tao_metal_try_cow_pf(cr2: u64) -> u8 {
    if crate::core::cow::try_handle_cow_pf(cr2) || crate::fs::mmapfs::try_handle_pf(cr2) {
        1
    } else {
        0
    }
}

#[no_mangle]
pub extern "C" fn tao_metal_exception_handler(frame: &ExceptionFrame) {
    // Se a falha veio de Ring 3 (CS & 3 == 3), mata só o processo faltoso e preserva o Kernel!
    if (frame.cs & 3) == 3 {
        serial_println!(
            "[TaoOS Ring3 FAULT] Vetor {} em RIP=0x{:016x} ERR=0x{:x} -> Processo encerrado!",
            frame.vector, frame.rip, frame.error_code
        );
        crate::core::uring::abort_user_process(frame.vector, frame.rip);
    }

    let name = match frame.vector {
        0 => "#DE (Divide Error)",
        6 => "#UD (Invalid Opcode)",
        8 => "#DF (Double Fault)",
        13 => "#GP (General Protection Fault)",
        14 => "#PF (Page Fault)",
        _ => "Excecao Desconhecida",
    };

    serial_println!("\n[TaoOS Metal EXCECAO] {}: RIP=0x{:016x} ERR=0x{:x}", name, frame.rip, frame.error_code);
    if frame.vector == 14 {
        let cr2: u64;
        unsafe { asm!("mov {}, cr2", out(reg) cr2, options(nomem, nostack)); }
        serial_println!("[TaoOS Metal EXCECAO] CR2=0x{:016x}", cr2);
    }
    crate::drivers::fb::with_console(|c| {
        use core::fmt::Write;
        c.set_fg(0x00F87171); // Vermelho
        let _ = writeln!(c, "\n[EXCECAO CPU] {}", name);
        let _ = writeln!(c, "RIP=0X{:X} ERR=0X{:X}", frame.rip, frame.error_code);
        if frame.vector == 14 {
            let cr2: u64;
            unsafe { asm!("mov {}, cr2", out(reg) cr2, options(nomem, nostack)); }
            let _ = writeln!(c, "CR2=0X{:X}", cr2);
        }
    });
}

pub fn init() {
    unsafe {
        let idt_ptr = core::ptr::addr_of_mut!(IDT) as *mut IdtEntry;
        (*idt_ptr.add(0)).set_handler(isr_stub_0 as *const () as u64);
        (*idt_ptr.add(2)).set_handler(isr_stub_2 as *const () as u64); // Vetor 2 = NMI (Non-Maskable Interrupt)
        (*idt_ptr.add(6)).set_handler(isr_stub_6 as *const () as u64);
        (*idt_ptr.add(8)).set_handler(isr_stub_8 as *const () as u64);
        (*idt_ptr.add(13)).set_handler(isr_stub_13 as *const () as u64);
        (*idt_ptr.add(14)).set_handler(isr_stub_14 as *const () as u64);
        (*idt_ptr.add(32)).set_handler(irq_stub_0 as *const () as u64);    // Vetor 0x20 = LAPIC Timer por núcleo
        (*idt_ptr.add(33)).set_handler(irq_stub_1 as *const () as u64);    // Vetor 0x21 = IRQ1 Teclado PS/2
        (*idt_ptr.add(34)).set_handler(irq_stub_wake as *const () as u64); // Vetor 0x22 = IPI Wake Multi-Core

        let idtr = IdtDescriptor {
            limit: (core::mem::size_of::<[IdtEntry; 256]>() - 1) as u16,
            base: idt_ptr as u64,
        };
        asm!("lidt [{}]", in(reg) &idtr, options(readonly, nostack, preserves_flags));
    }
}
