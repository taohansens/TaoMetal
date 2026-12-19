use core::arch::asm;

#[repr(C, packed)]
struct Tss {
    reserved1: u32,
    rsp0: u64,
    rsp1: u64,
    rsp2: u64,
    reserved2: u64,
    ist1: u64,
    ist2: u64,
    ist3: u64,
    ist4: u64,
    ist5: u64,
    ist6: u64,
    ist7: u64,
    reserved3: u64,
    reserved4: u16,
    iomap_base: u16,
}

#[repr(C, packed)]
struct GdtDescriptor {
    limit: u16,
    base: u64,
}

static mut GDT: [u64; 7] = [
    0,                  // 0x00: Null
    0x00209A0000000000, // 0x08: Kernel Code 64-bit (DPL 0)
    0x0000920000000000, // 0x10: Kernel Data (DPL 0)
    0x0000F20000000000, // 0x18: User Data (DPL 3)
    0x0020FA0000000000, // 0x20: User Code 64-bit (DPL 3)
    0,                  // 0x28: TSS low
    0,                  // 0x30: TSS high
];

static mut TSS: Tss = Tss {
    reserved1: 0,
    rsp0: 0,
    rsp1: 0,
    rsp2: 0,
    reserved2: 0,
    ist1: 0,
    ist2: 0,
    ist3: 0,
    ist4: 0,
    ist5: 0,
    ist6: 0,
    ist7: 0,
    reserved3: 0,
    reserved4: 0,
    iomap_base: 104,
};

/// Substitui a GDT da UEFI pela GDT própria do TaoOS, recarrega CS/DS/SS e ativa o TSS.
pub fn init(kernel_stack_top: u64) {
    unsafe {
        let tss_ptr = core::ptr::addr_of_mut!(TSS);
        (*tss_ptr).rsp0 = kernel_stack_top;

        let tss_addr = tss_ptr as u64;
        let tss_limit = (core::mem::size_of::<Tss>() - 1) as u64;

        let low = (tss_limit & 0xFFFF)
            | ((tss_addr & 0xFFFFFF) << 16)
            | (0x89u64 << 40)
            | (((tss_limit >> 16) & 0xF) << 48)
            | (((tss_addr >> 24) & 0xFF) << 56);
        let high = tss_addr >> 32;

        let gdt_ptr = core::ptr::addr_of_mut!(GDT) as *mut u64;
        *gdt_ptr.add(5) = low;
        *gdt_ptr.add(6) = high;

        let gdtr = GdtDescriptor {
            limit: (core::mem::size_of::<[u64; 7]>() - 1) as u16,
            base: gdt_ptr as u64,
        };

        asm!(
            "lgdt [{gdtr}]",
            // Recarrega CS para 0x08 usando far return (retfq)
            "push 0x08",
            "lea rax, [rip + 2f]",
            "push rax",
            "retfq",
            "2:",
            // Recarrega segmentos de dados para 0x10
            "mov ax, 0x10",
            "mov ds, ax",
            "mov es, ax",
            "mov fs, ax",
            "mov gs, ax",
            "mov ss, ax",
            // Carrega TSS (0x28 = índice 5)
            "mov ax, 0x28",
            "ltr ax",
            gdtr = in(reg) &gdtr,
            out("rax") _,
            options(preserves_flags)
        );
    }
}

/// Carrega a GDT 64-bits do Kernel nos núcleos secundários (APs) antes de habilitar interrupções.
pub fn init_ap() {
    unsafe {
        let gdt_ptr = core::ptr::addr_of!(GDT) as u64;
        let gdtr = GdtDescriptor {
            limit: (core::mem::size_of::<[u64; 7]>() - 1) as u16,
            base: gdt_ptr,
        };
        asm!(
            "lgdt [{gdtr}]",
            "push 0x08",
            "lea rax, [rip + 2f]",
            "push rax",
            "retfq",
            "2:",
            "mov ax, 0x10",
            "mov ds, ax",
            "mov es, ax",
            "mov fs, ax",
            "mov gs, ax",
            "mov ss, ax",
            gdtr = in(reg) &gdtr,
            out("rax") _,
            options(preserves_flags)
        );
    }
}
