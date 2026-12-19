use crate::arch::{entropy, security, tsc};
use crate::core::{mem, sched, uring};
use crate::drivers::fb;
use crate::fs::{storage, taofs};
use crate::net::stack as net;
use alloc::boxed::Box;
use core::fmt::Write;

#[allow(dead_code)]
pub struct TestSummary {
    pub passed: usize,
    pub total: usize,
}

fn report(name: &str, ok: bool, passed: &mut usize, total: &mut usize) {
    *total += 1;
    if ok {
        *passed += 1;
    }
    serial_println!("[TEST] {:<22} {}", name, if ok { "PASS" } else { "FAIL" });
    fb::with_console(|c| {
        c.set_fg(if ok { 0x004ADE80 } else { 0x00F87171 });
        let _ = writeln!(c, "  [{:<4}] {}", if ok { "PASS" } else { "FAIL" }, name);
    });
}

/// Executa a bateria completa de testes automatizados de kernel, segurança, disco, rede e Ring 3.
pub fn run_all() -> TestSummary {
    let mut passed = 0usize;
    let mut total = 0usize;

    serial_println!("[TAOOS CI] Iniciando bateria de testes automatizados...");
    fb::with_console(|c| {
        c.set_fg(0x0038BDF8);
        let _ = writeln!(c, "[SELFTEST] EXECUTANDO BATERIA AUTOMATIZADA:");
    });

    // 1. Memória física + Heap Per-CPU
    let mem_ok = if let Some(f) = mem::alloc_frame() {
        mem::free_frame(f);
        let b = Box::new(0x1337_7A05u64);
        *b == 0x1337_7A05u64
    } else {
        false
    };
    report("MEM_FRAME_HEAP", mem_ok, &mut passed, &mut total);

    // 2. TSC + CMOS RTC + RDRAND
    let rtc = entropy::read_rtc();
    let r1 = entropy::random_u64();
    let r2 = entropy::random_u64();
    let clk_ok = tsc::mhz() > 0 && rtc.year >= 2026 && r1 != r2;
    report("TSC_RTC_RDRAND", clk_ok, &mut passed, &mut total);

    // 3. Segurança Hardware + Syscall Pointer Guard
    let sec = security::audit();
    let sec_ok = sec.wp
        && sec.nxe
        && !uring::is_valid_user_range(0x20_0000, 32)
        && uring::is_valid_user_range(0x10_0000_0000, 32);
    report("SECURITY_HW_GUARD", sec_ok, &mut passed, &mut total);

    // 4. Ring 3 Sandbox (sys_write + sys_exit(42))
    let r3_ok = matches!(
        uring::run_builtin_sandbox(false),
        Ok(uring::UserRunOutcome::Exited(42))
    );
    report("RING3_SYSCALL_EXIT", r3_ok, &mut passed, &mut total);

    // 5. Ring 3 Fault Containment (#GP Vector 13)
    let fault_ok = matches!(
        uring::run_builtin_sandbox(true),
        Ok(uring::UserRunOutcome::Faulted { vector: 13, .. })
    );
    report("RING3_FAULT_ISOLATE", fault_ok, &mut passed, &mut total);

    // 6. Multi-Tarefa Preemptiva (CR3 + LAPIC Timer)
    let mt_ok = sched::run_preemptive_multitask() > 0;
    report("RING3_PREEMPT_MT", mt_ok, &mut passed, &mut total);

    // 7. Storage DMA (NVMe / AHCI)
    let disk_ok = if let (Some(dev), Some(buf)) = (storage::active_device(), mem::alloc_frame()) {
        let ok = dev.read_lba(0, buf).is_ok();
        mem::free_frame(buf);
        ok
    } else {
        false
    };
    report("DISK_DMA_READ", disk_ok, &mut passed, &mut total);

    // 8. TaoFS CoW + Deduplicação + Rollback
    if taofs::list().is_err() {
        let _ = taofs::format();
    }
    let fs_ok = match (
        taofs::put("__ci_a", b"TAO_CI_DATA"),
        taofs::put("__ci_b", b"TAO_CI_DATA"),
        taofs::get("__ci_a"),
        taofs::rollback(),
    ) {
        (Ok(_), Ok((_, _, dedup)), Ok((bytes, _)), Ok(_)) => dedup && bytes == b"TAO_CI_DATA",
        _ => false,
    };
    report("TAOFS_COW_DEDUP", fs_ok, &mut passed, &mut total);

    // 9. Rede Intel e1000 ARP + ICMP Ping
    let ping_ok = net::ping_gateway().map(|r| r.payload_ok).unwrap_or(false);
    report("NET_ARP_ICMP_PING", ping_ok, &mut passed, &mut total);

    // 10. Rede UDP + DNS
    let dns_ok = net::resolve_dns("google.com").is_ok();
    report("NET_UDP_DNS", dns_ok, &mut passed, &mut total);

    serial_println!("[TAOOS CI] RESULT: {}/{}", passed, total);
    fb::with_console(|c| {
        c.set_fg(if passed == total { 0x004ADE80 } else { 0x00FACC15 });
        let _ = writeln!(c, "[SELFTEST] RESULTADO: {}/{} PASSOU", passed, total);
    });

    TestSummary { passed, total }
}
