#![allow(dead_code)]

use crate::core::mem; 
use crate::arch::paging; 
use crate::drivers::pci; 
use alloc::string::String;
use core::sync::atomic::{fence, Ordering};

const QUEUE_DEPTH: usize = 64;

#[repr(C)]
#[derive(Copy, Clone, Default)]
struct NvmeSqEntry {
    cdw0: u32,
    nsid: u32,
    rsvd2: [u32; 2],
    mptr: u64,
    prp1: u64,
    prp2: u64,
    cdw10: u32,
    cdw11: u32,
    cdw12: u32,
    cdw13: u32,
    cdw14: u32,
    cdw15: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
struct NvmeCqEntry {
    dw0: u32,
    dw1: u32,
    sq_head_id: u32,
    cid_status: u32,
}

struct NvmeQueue {
    sq_phys: u64,
    cq_phys: u64,
    sq_tail: u16,
    cq_head: u16,
    cq_phase: u16,
    next_cid: u16,
    qid: u16,
}

impl NvmeQueue {
    fn new(qid: u16) -> Self {
        let sq_phys = mem::alloc_frame().expect("Sem frame para NVMe SQ");
        let cq_phys = mem::alloc_frame().expect("Sem frame para NVMe CQ");
        unsafe {
            core::ptr::write_bytes(sq_phys as *mut u8, 0, 4096);
            core::ptr::write_bytes(cq_phys as *mut u8, 0, 4096);
        }
        Self {
            sq_phys,
            cq_phys,
            sq_tail: 0,
            cq_head: 0,
            cq_phase: 1,
            next_cid: 1,
            qid,
        }
    }
}

pub struct NvmeController {
    bar0: u64,
    dstrd: u64,
    admin_q: NvmeQueue,
    io_q: NvmeQueue,
    pub model: String,
    pub serial: String,
    pub sector_size: u32,
    pub total_sectors: u64,
}

static mut NVME_CTRL: Option<NvmeController> = None;

#[inline]
unsafe fn mmio_read32(addr: u64) -> u32 {
    core::ptr::read_volatile(addr as *const u32)
}

#[inline]
unsafe fn mmio_write32(addr: u64, val: u32) {
    core::ptr::write_volatile(addr as *mut u32, val);
}

#[inline]
unsafe fn mmio_read64(addr: u64) -> u64 {
    let lo = mmio_read32(addr) as u64;
    let hi = mmio_read32(addr + 4) as u64;
    lo | (hi << 32)
}

#[inline]
unsafe fn mmio_write64(addr: u64, val: u64) {
    mmio_write32(addr, val as u32);
    mmio_write32(addr + 4, (val >> 32) as u32);
}

fn submit_and_wait(bar0: u64, dstrd: u64, q: &mut NvmeQueue, mut cmd: NvmeSqEntry) -> Result<u32, u16> {
    let cid = q.next_cid;
    q.next_cid = q.next_cid.wrapping_add(1).max(1);
    cmd.cdw0 = (cmd.cdw0 & 0xFFFF) | ((cid as u32) << 16);

    unsafe {
        let sq = q.sq_phys as *mut NvmeSqEntry;
        core::ptr::write_volatile(sq.add(q.sq_tail as usize), cmd);
        fence(Ordering::SeqCst);

        q.sq_tail = (q.sq_tail + 1) % (QUEUE_DEPTH as u16);
        let sq_db = bar0 + 0x1000 + (2 * q.qid as u64) * (4 << dstrd);
        mmio_write32(sq_db, q.sq_tail as u32);

        let cq = q.cq_phys as *const NvmeCqEntry;
        loop {
            let entry = core::ptr::read_volatile(cq.add(q.cq_head as usize));
            let phase = ((entry.cid_status >> 16) & 1) as u16;
            if phase == q.cq_phase {
                q.cq_head += 1;
                if q.cq_head == QUEUE_DEPTH as u16 {
                    q.cq_head = 0;
                    q.cq_phase ^= 1;
                }
                let cq_db = bar0 + 0x1000 + (2 * q.qid as u64 + 1) * (4 << dstrd);
                mmio_write32(cq_db, q.cq_head as u32);

                let status = ((entry.cid_status >> 17) & 0x7FFF) as u16;
                if status != 0 {
                    return Err(status);
                }
                return Ok(entry.dw0);
            }
            core::hint::spin_loop();
        }
    }
}

fn parse_ascii(bytes: &[u8]) -> String {
    let s = core::str::from_utf8(bytes).unwrap_or("NVMe");
    String::from(s.trim())
}

/// Descobre e inicializa o primeiro controlador NVMe (PCI Class 0x01, Subclass 0x08, ProgIF 0x02).
pub fn init() -> Option<&'static NvmeController> {
    let devs = pci::scan_bus();
    let nvme_dev = devs
        .into_iter()
        .find(|d| d.class_code == 0x01 && d.subclass == 0x08 && d.prog_if == 0x02)?;

    unsafe {
        // Habilita Memory Space (bit 1) + Bus Master DMA (bit 2) no PCI Command Register
        let cmd = pci::pci_read32(nvme_dev.bus, nvme_dev.dev, nvme_dev.func, 0x04);
        pci::pci_write32(nvme_dev.bus, nvme_dev.dev, nvme_dev.func, 0x04, cmd | 0x6);

        let bar0_lo = pci::pci_read32(nvme_dev.bus, nvme_dev.dev, nvme_dev.func, 0x10) as u64;
        let is_64bit = (bar0_lo & 0x6) == 0x4;
        let bar0_hi = if is_64bit {
            pci::pci_read32(nvme_dev.bus, nvme_dev.dev, nvme_dev.func, 0x14) as u64
        } else {
            0
        };
        let bar0 = (bar0_lo & !0xFu64) | (bar0_hi << 32);
        if bar0 == 0 {
            return None;
        }
        paging::ensure_mmio_mapped(bar0);

        let cap = mmio_read64(bar0 + 0x00);
        let dstrd = (cap >> 32) & 0xF;

        // 1. Reset do controlador (CC.EN = 0 -> aguarda CSTS.RDY = 0)
        let cc = mmio_read32(bar0 + 0x14);
        if (cc & 1) != 0 {
            mmio_write32(bar0 + 0x14, cc & !1);
            while (mmio_read32(bar0 + 0x1C) & 1) != 0 {
                core::hint::spin_loop();
            }
        }

        // 2. Configura Admin Queues (64 entradas cada)
        let mut admin_q = NvmeQueue::new(0);
        mmio_write32(bar0 + 0x24, (((QUEUE_DEPTH - 1) as u32) << 16) | ((QUEUE_DEPTH - 1) as u32));
        mmio_write64(bar0 + 0x28, admin_q.sq_phys);
        mmio_write64(bar0 + 0x30, admin_q.cq_phys);

        // 3. Habilita controlador: EN=1, IOSQES=6 (64B), IOCQES=4 (16B)
        mmio_write32(bar0 + 0x14, 0x0046_0001);
        while (mmio_read32(bar0 + 0x1C) & 1) == 0 {
            core::hint::spin_loop();
        }

        // 4. Identify Controller (Opcode 0x06, CNS=1)
        let id_buf = mem::alloc_frame().expect("Sem frame NVMe Identify");
        core::ptr::write_bytes(id_buf as *mut u8, 0, 4096);
        let id_ctrl_cmd = NvmeSqEntry {
            cdw0: 0x06,
            prp1: id_buf,
            cdw10: 1, // CNS = Identify Controller
            ..Default::default()
        };
        if submit_and_wait(bar0, dstrd, &mut admin_q, id_ctrl_cmd).is_err() {
            return None;
        }
        let raw = core::slice::from_raw_parts(id_buf as *const u8, 4096);
        let serial = parse_ascii(&raw[4..24]);
        let model = parse_ascii(&raw[24..64]);

        // 5. Identify Namespace 1 (Opcode 0x06, NSID=1, CNS=0)
        core::ptr::write_bytes(id_buf as *mut u8, 0, 4096);
        let id_ns_cmd = NvmeSqEntry {
            cdw0: 0x06,
            nsid: 1,
            prp1: id_buf,
            cdw10: 0, // CNS = Identify Namespace
            ..Default::default()
        };
        if submit_and_wait(bar0, dstrd, &mut admin_q, id_ns_cmd).is_err() {
            return None;
        }
        let nsze = core::ptr::read_unaligned(id_buf as *const u64);
        let flbas = raw[26] & 0x0F;
        let lbaf_offset = 128 + (flbas as usize) * 4;
        let lbads = raw[lbaf_offset + 2];
        let sector_size = 1u32 << lbads;
        mem::free_frame(id_buf);

        // 6. Cria I/O Completion Queue (QID=1) e I/O Submission Queue (QID=1)
        let io_q = NvmeQueue::new(1);
        let create_cq = NvmeSqEntry {
            cdw0: 0x05,
            prp1: io_q.cq_phys,
            cdw10: (((QUEUE_DEPTH - 1) as u32) << 16) | 1,
            cdw11: 1, // Physically Contiguous
            ..Default::default()
        };
        if submit_and_wait(bar0, dstrd, &mut admin_q, create_cq).is_err() {
            return None;
        }

        let create_sq = NvmeSqEntry {
            cdw0: 0x01,
            prp1: io_q.sq_phys,
            cdw10: (((QUEUE_DEPTH - 1) as u32) << 16) | 1,
            cdw11: (1 << 16) | 1, // CQID=1 | Physically Contiguous
            ..Default::default()
        };
        if submit_and_wait(bar0, dstrd, &mut admin_q, create_sq).is_err() {
            return None;
        }

        *core::ptr::addr_of_mut!(NVME_CTRL) = Some(NvmeController {
            bar0,
            dstrd,
            admin_q,
            io_q,
            model,
            serial,
            sector_size,
            total_sectors: nsze,
        });

        serial_println!(
            "[TaoOS NVMe] {} (SN: {}) | {} MB ({} setores de {}B)",
            (*core::ptr::addr_of!(NVME_CTRL)).as_ref()?.model,
            (*core::ptr::addr_of!(NVME_CTRL)).as_ref()?.serial,
            (nsze * (sector_size as u64)) / (1024 * 1024),
            nsze,
            sector_size
        );

        (&*core::ptr::addr_of!(NVME_CTRL)).as_ref()
    }
}

pub fn get_info() -> Option<&'static NvmeController> {
    unsafe { (&*core::ptr::addr_of!(NVME_CTRL)).as_ref() }
}

/// Lê 1 setor (LBA) via DMA direto no buffer físico `buf_phys` (alinhado em 4 KB).
pub fn read_lba(lba: u64, buf_phys: u64) -> Result<(), u16> {
    unsafe {
        let ctrl = (&mut *core::ptr::addr_of_mut!(NVME_CTRL)).as_mut().ok_or(0xFFFFu16)?;
        let cmd = NvmeSqEntry {
            cdw0: 0x02, // NVM Read
            nsid: 1,
            prp1: buf_phys,
            cdw10: lba as u32,
            cdw11: (lba >> 32) as u32,
            cdw12: 0, // 0 = 1 bloco (NLB = count - 1)
            ..Default::default()
        };
        submit_and_wait(ctrl.bar0, ctrl.dstrd, &mut ctrl.io_q, cmd).map(|_| ())
    }
}

/// Escreve 1 setor (LBA) via DMA direto do buffer físico `buf_phys` (alinhado em 4 KB).
pub fn write_lba(lba: u64, buf_phys: u64) -> Result<(), u16> {
    unsafe {
        let ctrl = (&mut *core::ptr::addr_of_mut!(NVME_CTRL)).as_mut().ok_or(0xFFFFu16)?;
        let cmd = NvmeSqEntry {
            cdw0: 0x01, // NVM Write
            nsid: 1,
            prp1: buf_phys,
            cdw10: lba as u32,
            cdw11: (lba >> 32) as u32,
            cdw12: 0, // 0 = 1 bloco
            ..Default::default()
        };
        submit_and_wait(ctrl.bar0, ctrl.dstrd, &mut ctrl.io_q, cmd).map(|_| ())
    }
}
