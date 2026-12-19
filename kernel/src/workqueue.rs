use crate::{apic, tsc};
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

const MAX_CORES: usize = 16;

static CORE_TICKS: [AtomicU64; MAX_CORES] = [
    AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0),
    AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0),
    AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0),
    AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0),
];

static CORE_DONE: [AtomicUsize; MAX_CORES] = [
    AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0),
    AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0),
    AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0),
    AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0),
];

static WORK_MODE: AtomicUsize = AtomicUsize::new(0); // 0 = hash, 1 = alloc_percpu, 2 = alloc_global
static WORK_ACTIVE: AtomicBool = AtomicBool::new(false);
static NEXT_TASK: AtomicUsize = AtomicUsize::new(0);
static TOTAL_TASKS: AtomicUsize = AtomicUsize::new(0);
static COMPLETED_TASKS: AtomicUsize = AtomicUsize::new(0);
static CHECKSUM_ACC: AtomicU64 = AtomicU64::new(0);

#[inline]
pub fn on_lapic_tick() {
    let id = apic::current_apic_id();
    if id < MAX_CORES {
        CORE_TICKS[id].fetch_add(1, Ordering::Relaxed);
    }
}

pub fn get_core_ticks(apic_id: usize) -> u64 {
    if apic_id < MAX_CORES {
        CORE_TICKS[apic_id].load(Ordering::Relaxed)
    } else {
        0
    }
}

/// Carga de trabalho de CPU pura executada por uma tarefa (soma de hashes determinísticos)
#[inline(never)]
fn run_task_unit(task_id: usize) -> u64 {
    let mut x = (task_id as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x1234_5678;
    for _ in 0..25_000 {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        x ^= x >> 17;
    }
    x
}

/// Loop chamado pelos núcleos secundários (APs): processa tarefas quando WORK_ACTIVE=true
pub fn worker_poll(apic_id: usize) {
    if !WORK_ACTIVE.load(Ordering::Acquire) {
        return;
    }
    let mode = WORK_MODE.load(Ordering::Relaxed);
    let total = TOTAL_TASKS.load(Ordering::Relaxed);
    let mut local_sum = 0u64;
    let mut local_count = 0usize;

    loop {
        let idx = NEXT_TASK.fetch_add(1, Ordering::Relaxed);
        if idx >= total {
            break;
        }
        if mode == 0 {
            local_sum ^= run_task_unit(idx);
        } else if mode == 1 {
            // Alocação via Per-CPU Cache (zero contenção entre núcleos!)
            let b = alloc::boxed::Box::new([idx as u64; 4]); // 32 bytes -> classe 64B
            local_sum ^= b[0];
        } else {
            // Alocação forçada no Lock Global (para comparar contenção!)
            unsafe {
                let layout = core::alloc::Layout::from_size_align_unchecked(32, 8);
                let ptr = crate::mem::global_heap_alloc(layout) as *mut u64;
                if !ptr.is_null() {
                    *ptr = idx as u64;
                    local_sum ^= *ptr;
                    crate::mem::global_heap_dealloc(ptr as *mut u8, layout);
                }
            }
        }
        local_count += 1;
    }

    if local_count > 0 {
        if apic_id < MAX_CORES {
            CORE_DONE[apic_id].fetch_add(local_count, Ordering::Relaxed);
        }
        CHECKSUM_ACC.fetch_xor(local_sum, Ordering::Relaxed);
        COMPLETED_TASKS.fetch_add(local_count, Ordering::Release);
    }
}

pub fn run_alloc_contention_benchmark(total_allocs: usize) -> (u64, u64) {
    // 1. Teste com Lock Global (como Linux/SOs simples sem tcache)
    WORK_MODE.store(2, Ordering::Relaxed);
    CHECKSUM_ACC.store(0, Ordering::Relaxed);
    COMPLETED_TASKS.store(0, Ordering::Relaxed);
    NEXT_TASK.store(0, Ordering::Relaxed);
    TOTAL_TASKS.store(total_allocs, Ordering::Relaxed);

    let t0 = tsc::read_tsc();
    WORK_ACTIVE.store(true, Ordering::Release);
    unsafe { apic::wake_all_aps(); }
    worker_poll(apic::current_apic_id());
    while COMPLETED_TASKS.load(Ordering::Acquire) < total_allocs {
        core::hint::spin_loop();
    }
    WORK_ACTIVE.store(false, Ordering::Release);
    let global_us = tsc::cycles_to_us(tsc::read_tsc().saturating_sub(t0));

    // 2. Teste com Cache Per-CPU Lock-Free (alinhado em 64B, zero contenção!)
    WORK_MODE.store(1, Ordering::Relaxed);
    CHECKSUM_ACC.store(0, Ordering::Relaxed);
    COMPLETED_TASKS.store(0, Ordering::Relaxed);
    NEXT_TASK.store(0, Ordering::Relaxed);
    TOTAL_TASKS.store(total_allocs, Ordering::Relaxed);

    let t1 = tsc::read_tsc();
    WORK_ACTIVE.store(true, Ordering::Release);
    unsafe { apic::wake_all_aps(); }
    worker_poll(apic::current_apic_id());
    while COMPLETED_TASKS.load(Ordering::Acquire) < total_allocs {
        core::hint::spin_loop();
    }
    WORK_ACTIVE.store(false, Ordering::Release);
    let percpu_us = tsc::cycles_to_us(tsc::read_tsc().saturating_sub(t1));

    WORK_MODE.store(0, Ordering::Relaxed);
    (global_us, percpu_us)
}

pub struct ParallelBenchResult {
    #[allow(dead_code)]
    pub total_tasks: usize,
    pub single_core_us: u64,
    pub multi_core_us: u64,
    pub per_core: [usize; MAX_CORES],
    pub checksum_ok: bool,
}

/// Compara execução Single-Core vs Multi-Core Lock-Free distribuída pelos 4 núcleos.
pub fn run_parallel_benchmark(total_tasks: usize) -> ParallelBenchResult {
    // 1. Baseline Single-Core (apenas núcleo 0)
    let t0 = tsc::read_tsc();
    let mut single_sum = 0u64;
    for i in 0..total_tasks {
        single_sum ^= run_task_unit(i);
    }
    let single_us = tsc::cycles_to_us(tsc::read_tsc().saturating_sub(t0));

    // 2. Execução Multi-Core (4 núcleos em paralelo via fila atômica + IPI Wake)
    for c in &CORE_DONE {
        c.store(0, Ordering::Relaxed);
    }
    CHECKSUM_ACC.store(0, Ordering::Relaxed);
    COMPLETED_TASKS.store(0, Ordering::Relaxed);
    NEXT_TASK.store(0, Ordering::Relaxed);
    TOTAL_TASKS.store(total_tasks, Ordering::Relaxed);

    let t1 = tsc::read_tsc();
    WORK_ACTIVE.store(true, Ordering::Release);
    unsafe { apic::wake_all_aps(); }

    // Núcleo 0 (BSP) também participa puxando tarefas da mesma fila!
    worker_poll(apic::current_apic_id());

    while COMPLETED_TASKS.load(Ordering::Acquire) < total_tasks {
        core::hint::spin_loop();
    }
    WORK_ACTIVE.store(false, Ordering::Release);
    let multi_us = tsc::cycles_to_us(tsc::read_tsc().saturating_sub(t1));

    let multi_sum = CHECKSUM_ACC.load(Ordering::Relaxed);

    let mut per_core = [0usize; MAX_CORES];
    for i in 0..MAX_CORES {
        per_core[i] = CORE_DONE[i].load(Ordering::Relaxed);
    }

    ParallelBenchResult {
        total_tasks,
        single_core_us: single_us,
        multi_core_us: multi_us,
        per_core,
        checksum_ok: single_sum == multi_sum,
    }
}
