use crate::tsc;
use alloc::string::String;
use core::arch::asm;

const IA32_PERFEVTSEL0: u32 = 0x186;
const IA32_PERFEVTSEL1: u32 = 0x187;
const IA32_PERFEVTSEL2: u32 = 0x188;
const IA32_PERFEVTSEL3: u32 = 0x189;
const IA32_PMC0: u32 = 0x0C1;
const IA32_PMC1: u32 = 0x0C2;
const IA32_PMC2: u32 = 0x0C3;
const IA32_PMC3: u32 = 0x0C4;
const IA32_PERF_GLOBAL_CTRL: u32 = 0x38F;

#[inline]
fn cpuid(leaf: u32, subleaf: u32) -> (u32, u32, u32, u32) {
    let eax: u32;
    let ebx: u32;
    let ecx: u32;
    let edx: u32;
    unsafe {
        // Nota: rbx é reservado pelo LLVM, então salvamos/restauramos via xchg/mov
        asm!(
            "push rbx",
            "cpuid",
            "mov {ebx_out:e}, ebx",
            "pop rbx",
            inout("eax") leaf => eax,
            ebx_out = out(reg) ebx,
            inout("ecx") subleaf => ecx,
            out("edx") edx,
            options(nomem, preserves_flags)
        );
    }
    (eax, ebx, ecx, edx)
}

#[inline]
unsafe fn rdmsr(msr: u32) -> u64 {
    let lo: u32;
    let hi: u32;
    asm!("rdmsr", in("ecx") msr, out("eax") lo, out("edx") hi, options(nomem, nostack));
    ((hi as u64) << 32) | (lo as u64)
}

#[inline]
unsafe fn wrmsr(msr: u32, val: u64) {
    asm!(
        "wrmsr",
        in("ecx") msr,
        in("eax") (val as u32),
        in("edx") ((val >> 32) as u32),
        options(nomem, nostack)
    );
}

pub struct PmuReport {
    pub brand: String,
    pub pmu_version: u8,
    pub gp_counters: u8,
    pub vmx_supported: bool,
    pub avx_supported: bool,
    pub l1_hit_ns_x10: u64,
    pub ram_miss_ns_x10: u64,
    pub hw_instructions: u64,
    pub hw_cycles: u64,
    pub hw_llc_misses: u64,
    pub hw_branch_misses: u64,
}

pub fn cpu_brand_string() -> String {
    let (max_ext, _, _, _) = cpuid(0x8000_0000, 0);
    if max_ext < 0x8000_0004 {
        return String::from("x86_64 Generic CPU");
    }
    let mut bytes = [0u8; 48];
    for (idx, leaf) in [0x8000_0002u32, 0x8000_0003, 0x8000_0004].iter().enumerate() {
        let (a, b, c, d) = cpuid(*leaf, 0);
        let base = idx * 16;
        bytes[base..base + 4].copy_from_slice(&a.to_le_bytes());
        bytes[base + 4..base + 8].copy_from_slice(&b.to_le_bytes());
        bytes[base + 8..base + 12].copy_from_slice(&c.to_le_bytes());
        bytes[base + 12..base + 16].copy_from_slice(&d.to_le_bytes());
    }
    let s = core::str::from_utf8(&bytes).unwrap_or("x86_64 CPU");
    String::from(s.trim_matches(|c: char| c == '\0' || c == ' '))
}

/// Mede a latência real da hierarquia de memória (L1 Cache Hit vs Pointer-Chasing RAM/LLC)
/// e lê contadores PMU de hardware (IPC, LLC Misses, Branch Misses) quando suportados pelo silício.
pub fn run_telemetry_probe() -> PmuReport {
    let brand = cpu_brand_string();
    let (_, _, c1, _) = cpuid(1, 0);
    let vmx_supported = (c1 & (1 << 5)) != 0;
    let avx_supported = (c1 & (1 << 28)) != 0;

    let (max_basic, _, _, _) = cpuid(0, 0);
    let (pmu_version, gp_counters) = if max_basic >= 0x0A {
        let (a, _, _, _) = cpuid(0x0A, 0);
        ((a & 0xFF) as u8, ((a >> 8) & 0xFF) as u8)
    } else {
        (0, 0)
    };

    let hw_active = pmu_version >= 2 && gp_counters >= 4;
    if hw_active {
        unsafe {
            wrmsr(IA32_PERF_GLOBAL_CTRL, 0);
            wrmsr(IA32_PMC0, 0);
            wrmsr(IA32_PMC1, 0);
            wrmsr(IA32_PMC2, 0);
            wrmsr(IA32_PMC3, 0);
            // Bit 22 (EN) | Bit 16 (USR) | Bit 17 (OS) = 0x430000
            wrmsr(IA32_PERFEVTSEL0, 0x0043_00C0); // Instructions Retired
            wrmsr(IA32_PERFEVTSEL1, 0x0043_003C); // Unhalted Core Cycles
            wrmsr(IA32_PERFEVTSEL2, 0x0043_412E); // LLC Misses
            wrmsr(IA32_PERFEVTSEL3, 0x0043_00C5); // Branch Misses
            wrmsr(IA32_PERF_GLOBAL_CTRL, 0xF);
        }
    }

    // 1. Sonda de L1 Cache Hit (10.000 leituras no mesmo bloco de 4 KB)
    let l1_buf = [1u64; 64];
    let t0 = tsc::read_tsc();
    let mut acc = 0u64;
    for i in 0..10_000usize {
        acc = acc.wrapping_add(unsafe { core::ptr::read_volatile(&l1_buf[i & 63]) });
    }
    core::hint::black_box(acc);
    let l1_cycles = tsc::read_tsc().saturating_sub(t0);

    // 2. Sonda de RAM / LLC Latency (Pointer-chasing com salto de 4 KB por passo em 4 MB)
    let mut ram_vec = alloc::vec![0usize; 512 * 1024]; // 4 MB
    let stride = 512; // 512 * 8 bytes = 4096 bytes (1 página por salto!)
    for i in 0..ram_vec.len() {
        ram_vec[i] = (i + stride) % ram_vec.len();
    }
    let t1 = tsc::read_tsc();
    let mut cur = 0usize;
    for _ in 0..10_000 {
        cur = unsafe { *ram_vec.get_unchecked(cur) };
    }
    core::hint::black_box(cur);
    let ram_cycles = tsc::read_tsc().saturating_sub(t1);

    let (hw_instructions, hw_cycles, hw_llc_misses, hw_branch_misses) = if hw_active {
        unsafe {
            wrmsr(IA32_PERF_GLOBAL_CTRL, 0);
            (
                rdmsr(IA32_PMC0),
                rdmsr(IA32_PMC1),
                rdmsr(IA32_PMC2),
                rdmsr(IA32_PMC3),
            )
        }
    } else {
        (0, 0, 0, 0)
    };

    PmuReport {
        brand,
        pmu_version,
        gp_counters,
        vmx_supported,
        avx_supported,
        l1_hit_ns_x10: tsc::cycles_to_ns(l1_cycles) / 1000,
        ram_miss_ns_x10: tsc::cycles_to_ns(ram_cycles) / 1000,
        hw_instructions,
        hw_cycles,
        hw_llc_misses,
        hw_branch_misses,
    }
}
