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
unsafe fn sys_tcp_accept(buf: &mut [u8]) -> usize {
    let n: u64;
    asm!(
        "syscall",
        in("rax") 10u64,
        in("rdi") buf.as_mut_ptr() as u64,
        in("rsi") buf.len() as u64,
        lateout("rax") n,
        out("rcx") _,
        out("r11") _,
        options(nostack)
    );
    n as usize
}

#[inline(always)]
unsafe fn sys_tcp_reply(buf: &[u8]) {
    asm!(
        "syscall",
        in("rax") 11u64,
        in("rdi") buf.as_ptr() as u64,
        in("rsi") buf.len() as u64,
        lateout("rax") _,
        out("rcx") _,
        out("r11") _,
        options(nostack)
    );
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
        sys_write("[HTTPD.BIN] SERVIDOR HTTP EM RING 3 (PORTA 80 / LOCALHOST:8080)\n");
        sys_write("            PRESSIONE QUALQUER TECLA PARA ENCERRAR...\n");

        let mut req = [0u8; 512];
        let mut reqs: u64 = 0;

        loop {
            let n = sys_tcp_accept(&mut req);
            if n == 0 {
                break;
            }
            reqs += 1;

            // Formata JSON + HTTP/1.1 200 OK 100% em Ring 3 sem alloc!
            let mut resp = [0u8; 256];
            let prefix = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{\"service\":\"httpd.bin\",\"ring\":3,\"isolated\":true,\"requests\":";
            let mut pos = prefix.len();
            resp[..pos].copy_from_slice(prefix);

            // Converte reqs para ASCII decimal
            let mut tmp = [0u8; 20];
            let mut ti = 0;
            let mut v = reqs;
            while v > 0 {
                tmp[ti] = b'0' + (v % 10) as u8;
                v /= 10;
                ti += 1;
            }
            while ti > 0 {
                ti -= 1;
                resp[pos] = tmp[ti];
                pos += 1;
            }
            resp[pos] = b'}';
            pos += 1;
            resp[pos] = b'\n';
            pos += 1;

            sys_tcp_reply(&resp[..pos]);
        }

        sys_exit(reqs);
    }
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    unsafe { sys_exit(1) }
}
