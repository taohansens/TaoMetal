use core::arch::asm;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const PIC1_CMD: u16 = 0x20;
const PIC1_DATA: u16 = 0x21;
const PIC2_CMD: u16 = 0xA0;
const PIC2_DATA: u16 = 0xA1;
const KBD_DATA_PORT: u16 = 0x60;

const BUF_CAP: usize = 128;
static mut KEY_BUF: [u8; BUF_CAP] = [0; BUF_CAP];
static HEAD: AtomicUsize = AtomicUsize::new(0);
static TAIL: AtomicUsize = AtomicUsize::new(0);
static SHIFT_HELD: AtomicBool = AtomicBool::new(false);

#[inline]
unsafe fn outb(port: u16, val: u8) {
    asm!("out dx, al", in("dx") port, in("al") val, options(nomem, nostack, preserves_flags));
}

#[inline]
unsafe fn inb(port: u16) -> u8 {
    let val: u8;
    asm!("in al, dx", out("al") val, in("dx") port, options(nomem, nostack, preserves_flags));
    val
}

#[inline]
unsafe fn io_wait() {
    outb(0x80, 0);
}

/// Remapeia PIC 8259 para vetores 0x20..0x2F e habilita IRQ1 (Teclado PS/2 -> vetor 0x21).
pub fn init_pic_and_keyboard() {
    unsafe {
        outb(PIC1_CMD, 0x11);
        io_wait();
        outb(PIC2_CMD, 0x11);
        io_wait();

        outb(PIC1_DATA, 0x20); // Master -> 0x20..0x27
        io_wait();
        outb(PIC2_DATA, 0x28); // Slave  -> 0x28..0x2F
        io_wait();

        outb(PIC1_DATA, 4);
        io_wait();
        outb(PIC2_DATA, 2);
        io_wait();

        outb(PIC1_DATA, 0x01);
        io_wait();
        outb(PIC2_DATA, 0x01);
        io_wait();

        // Máscara: bit 1 zerado (0xFD = 1111_1101) -> habilita apenas IRQ1 (Teclado)
        outb(PIC1_DATA, 0xFD);
        outb(PIC2_DATA, 0xFF);

        // Limpa qualquer byte pendente no buffer do controlador PS/2
        while (inb(0x64) & 1) != 0 {
            let _ = inb(KBD_DATA_PORT);
        }
    }
}

pub fn on_irq1() {
    unsafe {
        let scancode = inb(KBD_DATA_PORT);
        outb(PIC1_CMD, 0x20); // EOI

        match scancode {
            0x2A | 0x36 => {
                SHIFT_HELD.store(true, Ordering::Relaxed);
                return;
            }
            0xAA | 0xB6 => {
                SHIFT_HELD.store(false, Ordering::Relaxed);
                return;
            }
            _ => {}
        }

        // Ignora break codes (tecla solta: bit 7 ligado)
        if (scancode & 0x80) != 0 {
            return;
        }

        let shift = SHIFT_HELD.load(Ordering::Relaxed);
        if let Some(ch) = scancode_to_ascii(scancode, shift) {
            let h = HEAD.load(Ordering::Relaxed);
            let next = (h + 1) % BUF_CAP;
            if next != TAIL.load(Ordering::Acquire) {
                (*core::ptr::addr_of_mut!(KEY_BUF))[h] = ch;
                HEAD.store(next, Ordering::Release);
            }
        }
    }
}

pub fn pop_char() -> Option<u8> {
    let t = TAIL.load(Ordering::Relaxed);
    if t == HEAD.load(Ordering::Acquire) {
        return None;
    }
    let ch = unsafe { (*core::ptr::addr_of!(KEY_BUF))[t] };
    TAIL.store((t + 1) % BUF_CAP, Ordering::Release);
    Some(ch)
}

pub fn reboot_system() -> ! {
    unsafe {
        // Pulso de reset no controlador de teclado 8042 (porta 0x64 -> 0xFE)
        outb(0x64, 0xFE);
        loop {
            asm!("hlt");
        }
    }
}

fn scancode_to_ascii(sc: u8, shift: bool) -> Option<u8> {
    let ch = match sc {
        0x02 => if shift { b'!' } else { b'1' },
        0x03 => b'2',
        0x04 => b'3',
        0x05 => b'4',
        0x06 => b'5',
        0x07 => b'6',
        0x08 => b'7',
        0x09 => b'8',
        0x0A => b'9',
        0x0B => b'0',
        0x0C => if shift { b'_' } else { b'-' },
        0x0D => if shift { b'+' } else { b'=' },
        0x0E => 0x08, // Backspace
        0x10 => b'q',
        0x11 => b'w',
        0x12 => b'e',
        0x13 => b'r',
        0x14 => b't',
        0x15 => b'y',
        0x16 => b'u',
        0x17 => b'i',
        0x18 => b'o',
        0x19 => b'p',
        0x1C => b'\n',
        0x1E => b'a',
        0x1F => b's',
        0x20 => b'd',
        0x21 => b'f',
        0x22 => b'g',
        0x23 => b'h',
        0x24 => b'j',
        0x25 => b'k',
        0x26 => b'l',
        0x2C => b'z',
        0x2D => b'x',
        0x2E => b'c',
        0x2F => b'v',
        0x30 => b'b',
        0x31 => b'n',
        0x32 => b'm',
        0x33 => b',',
        0x34 => b'.',
        0x35 => b'/',
        0x39 => b' ',
        _ => return None,
    };
    Some(ch)
}
