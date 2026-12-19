use crate::arch::acpi::AcpiInfo;
use core::arch::asm;
use core::sync::atomic::{AtomicU64, Ordering};

static LAPIC_BASE: AtomicU64 = AtomicU64::new(0xFEE0_0000);

#[inline]
unsafe fn outb(port: u16, val: u8) {
    asm!("out dx, al", in("dx") port, in("al") val, options(nomem, nostack, preserves_flags));
}

#[inline]
unsafe fn io_wait() {
    outb(0x80, 0);
}

#[inline]
unsafe fn lapic_write(base: u64, offset: u64, val: u32) {
    core::ptr::write_volatile((base + offset) as *mut u32, val);
}

#[inline]
unsafe fn lapic_read(base: u64, offset: u64) -> u32 {
    core::ptr::read_volatile((base + offset) as *const u32)
}

#[inline]
unsafe fn ioapic_write(ioapic_base: u64, reg: u32, val: u32) {
    core::ptr::write_volatile(ioapic_base as *mut u32, reg);
    core::ptr::write_volatile((ioapic_base + 0x10) as *mut u32, val);
}

/// Mascara completamente o PIC 8259 legado para que apenas LAPIC + IOAPIC entreguem IRQs.
unsafe fn disable_legacy_pic() {
    outb(0x20, 0x11);
    io_wait();
    outb(0xA0, 0x11);
    io_wait();
    outb(0x21, 0x20);
    io_wait();
    outb(0xA1, 0x28);
    io_wait();
    outb(0x21, 4);
    io_wait();
    outb(0xA1, 2);
    io_wait();
    outb(0x21, 0x01);
    io_wait();
    outb(0xA1, 0x01);
    io_wait();
    // Mascara todas as 16 linhas do PIC legado (0xFF)
    outb(0x21, 0xFF);
    outb(0xA1, 0xFF);
}

/// Habilita o Local APIC do núcleo atual (SVR = 0x1FF, TPR = 0).
pub unsafe fn enable_local_apic() {
    let base = LAPIC_BASE.load(Ordering::Relaxed);
    lapic_write(base, 0x80, 0);     // Task Priority = 0 (aceita todas as IRQs)
    lapic_write(base, 0xF0, 0x1FF); // Spurious Vector 0xFF + Bit 8 (Software Enable)
}

/// Inicializa LAPIC + IOAPIC, desativa o PIC legado e roteia IRQ1 (Teclado) para o vetor 0x21.
pub fn init(acpi: &AcpiInfo) {
    let lapic = if acpi.local_apic_addr != 0 {
        acpi.local_apic_addr
    } else {
        0xFEE0_0000
    };
    let ioapic = if acpi.ioapic_addr != 0 {
        acpi.ioapic_addr
    } else {
        0xFEC0_0000
    };

    LAPIC_BASE.store(lapic, Ordering::Relaxed);

    unsafe {
        disable_legacy_pic();
        enable_local_apic();

        let bsp_apic_id = (lapic_read(lapic, 0x20) >> 24) as u32;
        let gsi = acpi.irq1_gsi;
        let redtbl_low = 0x10 + gsi * 2;
        let redtbl_high = 0x10 + gsi * 2 + 1;

        // Roteia GSI do Teclado (IRQ1) para o vetor 0x21 da IDT no núcleo BSP
        ioapic_write(ioapic, redtbl_high, bsp_apic_id << 24);
        ioapic_write(ioapic, redtbl_low, 0x0000_0021);
    }
}

/// Configura o Timer do Local APIC em modo Tickless (mascarado enquanto ocioso = 0 interrupções inúteis).
pub unsafe fn init_tickless_timer() {
    let base = LAPIC_BASE.load(Ordering::Relaxed);
    lapic_write(base, 0x3E0, 0x3);            // Divide by 16
    lapic_write(base, 0x320, 0x10000 | 0x20); // LVT Timer: Masked (bit 16) | Vetor 0x20
    lapic_write(base, 0x380, 0);
}

/// Agenda 1 única interrupção futura (One-Shot) no Timer LAPIC deste núcleo e volta para Tickless depois.
#[allow(dead_code)]
pub unsafe fn schedule_oneshot_timer(ticks: u32) {
    let base = LAPIC_BASE.load(Ordering::Relaxed);
    lapic_write(base, 0x3E0, 0x3);  // Divide by 16
    lapic_write(base, 0x320, 0x20); // LVT Timer: One-Shot (bit 17=0, bit 16=0) | Vetor 0x20
    lapic_write(base, 0x380, ticks);
}

/// Envia um IPI (All-Excluding-Self, vetor 0x22) para acordar todos os APs instantaneamente do `hlt`.
#[allow(dead_code)]
pub unsafe fn wake_all_aps() {
    let base = LAPIC_BASE.load(Ordering::Relaxed);
    lapic_write(base, 0x310, 0);
    lapic_write(base, 0x300, 0x000C_4022); // Shorthand=11 (All-Excluding-Self), Assert, Fixed, Vetor 0x22
}

/// Envia um IPI direcionado apenas ao núcleo dono do dado quente na cache L1/L2.
#[allow(dead_code)]
pub unsafe fn send_ipi(target_apic_id: usize, vector: u8) {
    let base = LAPIC_BASE.load(Ordering::Relaxed);
    lapic_write(base, 0x310, (target_apic_id as u32) << 24);
    lapic_write(base, 0x300, 0x0000_4000 | (vector as u32));
}

/// Envia uma NMI (Non-Maskable Interrupt) para o núcleo alvo.
#[allow(dead_code)]
pub unsafe fn send_nmi(target_apic_id: usize) {
    let base = LAPIC_BASE.load(Ordering::Relaxed);
    lapic_write(base, 0x310, (target_apic_id as u32) << 24);
    lapic_write(base, 0x300, 0x0000_4400); // Delivery Mode = 100 (NMI), Assert
}

/// Retorna o APIC_ID do núcleo que está executando esta instrução.
#[inline]
pub fn current_apic_id() -> usize {
    let base = LAPIC_BASE.load(Ordering::Relaxed);
    unsafe { (lapic_read(base, 0x20) >> 24) as usize }
}

/// Envia End-Of-Interrupt (EOI) direto via MMIO no LAPIC (nanossegundos, sem `outb` legado!).
#[inline]
pub unsafe fn send_eoi() {
    let base = LAPIC_BASE.load(Ordering::Relaxed);
    lapic_write(base, 0xB0, 0);
}
