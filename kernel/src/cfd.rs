use crate::{apic, smp, tsc};
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

const BUF_WORDS: usize = 32 * 1024; // 256 KB (cabe inteiro na L2 privada do núcleo!)

type ComputeFn = extern "C" fn(*const u64, usize, u64) -> u64;

/// Cápsula de execução de exatamente 64 bytes (1 Cache Line):
/// Em vez de mover 256 KB pela RAM, movemos apenas 64 bytes para o núcleo dono do dado!
#[repr(C, align(64))]
struct ComputeCapsule {
    func: AtomicUsize,
    data_ptr: AtomicUsize,
    len: AtomicUsize,
    arg: AtomicU64,
    result: AtomicU64,
    ready: AtomicBool,
    done: AtomicBool,
}

impl ComputeCapsule {
    const fn empty() -> Self {
        Self {
            func: AtomicUsize::new(0),
            data_ptr: AtomicUsize::new(0),
            len: AtomicUsize::new(0),
            arg: AtomicU64::new(0),
            result: AtomicU64::new(0),
            ready: AtomicBool::new(false),
            done: AtomicBool::new(false),
        }
    }
}

static CAPSULE: ComputeCapsule = ComputeCapsule::empty();
static OWNER_APIC_ID: AtomicUsize = AtomicUsize::new(usize::MAX);
static WARM_REQUEST: AtomicBool = AtomicBool::new(false);
static WARM_DONE: AtomicBool = AtomicBool::new(false);
static mut HOT_DATA_PTR: usize = 0;

#[no_mangle]
extern "C" fn warm_l2_kernel(ptr: *const u64, len: usize) {
    let mut_ptr = ptr as *mut u64;
    for i in 0..len {
        unsafe {
            core::ptr::write_volatile(mut_ptr.add(i), (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        }
    }
}

#[no_mangle]
extern "C" fn compute_fn_on_hot_data(ptr: *const u64, len: usize, salt: u64) -> u64 {
    let mut acc = salt;
    let slice = unsafe { core::slice::from_raw_parts(ptr, len) };
    for &v in slice {
        acc = acc.wrapping_add(v ^ (v >> 13));
    }
    acc
}

/// Executado pelo núcleo dono da cache (ex: Core 1) quando recebe IPI direcionado `0x22`.
pub fn poll(apic_id: usize) {
    if apic_id != OWNER_APIC_ID.load(Ordering::Acquire) {
        return;
    }

    if WARM_REQUEST.swap(false, Ordering::AcqRel) {
        let ptr = unsafe { *core::ptr::addr_of!(HOT_DATA_PTR) } as *const u64;
        if !ptr.is_null() {
            warm_l2_kernel(ptr, BUF_WORDS);
        }
        WARM_DONE.store(true, Ordering::Release);
    }

    if CAPSULE.ready.load(Ordering::Acquire) {
        let fn_addr = CAPSULE.func.load(Ordering::Relaxed);
        let ptr = CAPSULE.data_ptr.load(Ordering::Relaxed) as *const u64;
        let len = CAPSULE.len.load(Ordering::Relaxed);
        let arg = CAPSULE.arg.load(Ordering::Relaxed);
        let func: ComputeFn = unsafe { core::mem::transmute(fn_addr) };
        let res = func(ptr, len, arg);
        CAPSULE.result.store(res, Ordering::Relaxed);
        CAPSULE.ready.store(false, Ordering::Relaxed);
        CAPSULE.done.store(true, Ordering::Release);
    }
}

pub struct CfdResult {
    pub owner_apic: usize,
    pub capsule_bytes: usize,
    pub data_kb: usize,
    pub dispatch_us: u64,
    pub checksum: u64,
}

/// Aquece 256 KB na cache privada do Core 1 e despacha apenas 64 bytes (`ComputeCapsule`)
/// via IPI direcionado para computar no local onde o dado já reside.
pub fn run_compute_follows_data() -> CfdResult {
    let buf: Vec<u64> = vec![0u64; BUF_WORDS];
    let data_ptr = buf.as_ptr() as usize;

    let owner = if smp::active_cpus() > 1 { 1 } else { apic::current_apic_id() };
    OWNER_APIC_ID.store(owner, Ordering::Release);
    unsafe { *core::ptr::addr_of_mut!(HOT_DATA_PTR) = data_ptr; }

    if owner == apic::current_apic_id() {
        warm_l2_kernel(buf.as_ptr(), BUF_WORDS);
        let t0 = tsc::read_tsc();
        let csum = compute_fn_on_hot_data(buf.as_ptr(), BUF_WORDS, 0xCAFE_BABE);
        let dispatch_us = tsc::cycles_to_us(tsc::read_tsc().saturating_sub(t0));
        return CfdResult {
            owner_apic: owner,
            capsule_bytes: core::mem::size_of::<ComputeCapsule>(),
            data_kb: (BUF_WORDS * 8) / 1024,
            dispatch_us,
            checksum: csum,
        };
    }

    // 1. Core 1 aquece os 256 KB na própria cache L1/L2
    WARM_DONE.store(false, Ordering::Release);
    WARM_REQUEST.store(true, Ordering::Release);
    unsafe { apic::send_ipi(owner, 0x22); }
    while !WARM_DONE.load(Ordering::Acquire) {
        core::hint::spin_loop();
    }

    // 2. BSP empacota apenas 64 bytes (ComputeCapsule) e envia via IPI direcionado para o Core 1
    CAPSULE.done.store(false, Ordering::Release);
    CAPSULE.func.store(compute_fn_on_hot_data as *const () as usize, Ordering::Relaxed);
    CAPSULE.data_ptr.store(data_ptr, Ordering::Relaxed);
    CAPSULE.len.store(BUF_WORDS, Ordering::Relaxed);
    CAPSULE.arg.store(0xCAFE_BABE, Ordering::Relaxed);

    let t0 = tsc::read_tsc();
    CAPSULE.ready.store(true, Ordering::Release);
    unsafe { apic::send_ipi(owner, 0x22); }
    while !CAPSULE.done.load(Ordering::Acquire) {
        core::hint::spin_loop();
    }
    let dispatch_us = tsc::cycles_to_us(tsc::read_tsc().saturating_sub(t0));

    core::hint::black_box(&buf);
    CfdResult {
        owner_apic: owner,
        capsule_bytes: core::mem::size_of::<ComputeCapsule>(),
        data_kb: (BUF_WORDS * 8) / 1024,
        dispatch_us,
        checksum: CAPSULE.result.load(Ordering::Relaxed),
    }
}
