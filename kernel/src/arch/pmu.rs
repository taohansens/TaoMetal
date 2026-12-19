use alloc::string::String;
use core::arch::asm;

#[inline]
fn cpuid(leaf: u32, subleaf: u32) -> (u32, u32, u32, u32) {
    let eax: u32;
    let ebx: u32;
    let ecx: u32;
    let edx: u32;
    unsafe {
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

pub struct CpuInfo {
    pub brand: String,
    pub pmu_version: u8,
    pub gp_counters: u8,
    pub vmx_supported: bool,
    pub avx_supported: bool,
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

pub fn probe_cpu_info() -> CpuInfo {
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

    CpuInfo {
        brand,
        pmu_version,
        gp_counters,
        vmx_supported,
        avx_supported,
    }
}
