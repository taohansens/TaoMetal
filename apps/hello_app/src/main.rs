#![no_std]
#![no_main]

use core::arch::asm;
use core::panic::PanicInfo;

#[inline(always)]
unsafe fn sys_write(msg: &str) {
    asm!(
        "syscall",
        in("rax") 1u64,
        in("rdi") msg.as_ptr() as u64,
        in("rsi") msg.len() as u64,
        lateout("rax") _,
        out("rcx") _,
        out("r11") _,
        options(nostack)
    );
}

#[inline(always)]
unsafe fn sys_time_us() -> u64 {
    let us: u64;
    asm!(
        "syscall",
        in("rax") 2u64,
        lateout("rax") us,
        out("rcx") _,
        out("r11") _,
        options(nostack)
    );
    us
}

#[inline(always)]
unsafe fn sys_exit(code: u64) -> ! {
    asm!(
        "syscall",
        in("rax") 60u64,
        in("rdi") code,
        options(noreturn)
    );
}

#[no_mangle]
#[link_section = ".text.start"]
pub extern "C" fn _start() -> ! {
    unsafe {
        let _t = sys_time_us();
        sys_write("[HELLO.BIN] APP RUST NO_STD CARREGADO DO TAOFS EM RING 3!\n");
        sys_exit(77);
    }
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    unsafe { sys_exit(1) }
}
