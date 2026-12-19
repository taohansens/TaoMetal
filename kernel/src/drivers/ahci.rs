#![allow(dead_code)]

use crate::core::mem; 
use crate::arch::paging; 
use crate::drivers::pci; 
use alloc::string::String;
use core::sync::atomic::{fence, Ordering};

const SATA_SIG_ATA: u32 = 0x0000_0101;
const ATA_CMD_READ_DMA_EX: u8 = 0x25;
const ATA_CMD_WRITE_DMA_EX: u8 = 0x35;
const ATA_CMD_IDENTIFY: u8 = 0xEC;

#[repr(C)]
#[derive(Copy, Clone, Default)]
struct HbaCmdHeader {
    flags: u16, // CFL (bits 0..4), W (bit 6)
    prdtl: u16,
    prdbc: u32,
    ctba: u32,
    ctbau: u32,
    rsvd: [u32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
struct HbaPrdtEntry {
    dba: u32,
    dbau: u32,
    rsvd: u32,
    dbc: u32, // byte count - 1
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
struct FisRegH2D {
    fis_type: u8, // 0x27
    pmport_c: u8, // bit 7 = 1 (Command)
    command: u8,
    featurel: u8,
    lba0: u8,
    lba1: u8,
    lba2: u8,
    device: u8,
    lba3: u8,
    lba4: u8,
    lba5: u8,
    featureh: u8,
    countl: u8,
    counth: u8,
    icc: u8,
    control: u8,
    rsvd: [u8; 4],
}

pub struct AhciController {
    port_base: u64,
    clb_phys: u64,
    ctba_phys: u64,
    pub model: String,
    pub total_sectors: u64,
    pub rotational: bool,
}

static mut AHCI_CTRL: Option<AhciController> = None;

#[inline]
unsafe fn mmio_read32(addr: u64) -> u32 {
    core::ptr::read_volatile(addr as *const u32)
}

#[inline]
unsafe fn mmio_write32(addr: u64, val: u32) {
    core::ptr::write_volatile(addr as *mut u32, val);
}

unsafe fn stop_port(port_base: u64) {
    let mut cmd = mmio_read32(port_base + 0x18);
    cmd &= !((1 << 0) | (1 << 4)); // Clear ST & FRE
    mmio_write32(port_base + 0x18, cmd);
    for _ in 0..1_000_000 {
        let c = mmio_read32(port_base + 0x18);
        if (c & ((1 << 14) | (1 << 15))) == 0 {
            break;
        }
        core::hint::spin_loop();
    }
}

unsafe fn start_port(port_base: u64) {
    while (mmio_read32(port_base + 0x18) & (1 << 15)) != 0 {
        core::hint::spin_loop();
    }
    let mut cmd = mmio_read32(port_base + 0x18);
    cmd |= (1 << 4) | (1 << 0); // Set FRE & ST
    mmio_write32(port_base + 0x18, cmd);
}

unsafe fn issue_ata_cmd(
    port_base: u64,
    clb_phys: u64,
    ctba_phys: u64,
    cmd_op: u8,
    lba: u64,
    buf_phys: u64,
    write: bool,
) -> Result<(), u16> {
    // Aguarda BSY (bit 7) e DRQ (bit 3) limparem em PxTFD (0x20)
    for _ in 0..1_000_000 {
        if (mmio_read32(port_base + 0x20) & 0x88) == 0 {
            break;
        }
        core::hint::spin_loop();
    }

    mmio_write32(port_base + 0x10, 0xFFFF_FFFF); // Clear PxIS

    let hdr = clb_phys as *mut HbaCmdHeader;
    core::ptr::write_volatile(
        hdr,
        HbaCmdHeader {
            flags: 5 | if write { 1 << 6 } else { 0 }, // 5 DWORDS (20B FisRegH2D)
            prdtl: 1,
            prdbc: 0,
            ctba: ctba_phys as u32,
            ctbau: (ctba_phys >> 32) as u32,
            rsvd: [0; 4],
        },
    );

    core::ptr::write_bytes(ctba_phys as *mut u8, 0, 256);
    let fis = ctba_phys as *mut FisRegH2D;
    core::ptr::write_volatile(
        fis,
        FisRegH2D {
            fis_type: 0x27,
            pmport_c: 0x80,
            command: cmd_op,
            lba0: (lba & 0xFF) as u8,
            lba1: ((lba >> 8) & 0xFF) as u8,
            lba2: ((lba >> 16) & 0xFF) as u8,
            device: if cmd_op == ATA_CMD_IDENTIFY { 0 } else { 1 << 6 }, // LBA mode
            lba3: ((lba >> 24) & 0xFF) as u8,
            lba4: ((lba >> 32) & 0xFF) as u8,
            lba5: ((lba >> 40) & 0xFF) as u8,
            countl: 1,
            ..Default::default()
        },
    );

    let prdt = (ctba_phys + 0x80) as *mut HbaPrdtEntry;
    core::ptr::write_volatile(
        prdt,
        HbaPrdtEntry {
            dba: buf_phys as u32,
            dbau: (buf_phys >> 32) as u32,
            rsvd: 0,
            dbc: 511, // 512 bytes (N - 1)
        },
    );

    fence(Ordering::SeqCst);
    mmio_write32(port_base + 0x38, 1); // PxCI slot 0

    loop {
        if (mmio_read32(port_base + 0x38) & 1) == 0 {
            break;
        }
        if (mmio_read32(port_base + 0x10) & (1 << 30)) != 0 {
            return Err(0xE1); // Task File Error
        }
        core::hint::spin_loop();
    }

    let tfd = mmio_read32(port_base + 0x20);
    if (tfd & 0x01) != 0 {
        return Err((tfd & 0xFF) as u16);
    }
    Ok(())
}

fn parse_ata_model(words: &[u16; 256]) -> String {
    let mut bytes = [0u8; 40];
    for i in 0..20 {
        let w = words[27 + i];
        bytes[i * 2] = (w >> 8) as u8;
        bytes[i * 2 + 1] = (w & 0xFF) as u8;
    }
    let s = core::str::from_utf8(&bytes).unwrap_or("SATA Drive");
    String::from(s.trim())
}

/// Descobre e inicializa o primeiro controlador SATA/AHCI (PCI Class 0x01, Subclass 0x06, ProgIF 0x01).
pub fn init() -> Option<&'static AhciController> {
    let devs = pci::scan_bus();
    let ahci_dev = devs
        .into_iter()
        .find(|d| d.class_code == 0x01 && d.subclass == 0x06 && d.prog_if == 0x01)?;

    unsafe {
        let cmd = pci::pci_read32(ahci_dev.bus, ahci_dev.dev, ahci_dev.func, 0x04);
        pci::pci_write32(ahci_dev.bus, ahci_dev.dev, ahci_dev.func, 0x04, cmd | 0x6);

        let abar = (pci::pci_read32(ahci_dev.bus, ahci_dev.dev, ahci_dev.func, 0x24) & !0xFu32) as u64;
        if abar == 0 {
            return None;
        }
        paging::ensure_mmio_mapped(abar);

        let ghc = mmio_read32(abar + 0x04);
        mmio_write32(abar + 0x04, ghc | (1 << 31)); // GHC.AE = 1

        let pi = mmio_read32(abar + 0x0C);
        let mut active_port_base = 0u64;
        for port in 0..32u64 {
            if (pi & (1 << port)) == 0 {
                continue;
            }
            let pbase = abar + 0x100 + port * 0x80;
            let ssts = mmio_read32(pbase + 0x28);
            let det = ssts & 0xF;
            let ipm = (ssts >> 8) & 0xF;
            if det == 3 && ipm == 1 && mmio_read32(pbase + 0x24) == SATA_SIG_ATA {
                active_port_base = pbase;
                break;
            }
        }
        if active_port_base == 0 {
            return None;
        }

        stop_port(active_port_base);

        let clb_phys = mem::alloc_frame().expect("Sem frame AHCI CLB");
        let fb_phys = mem::alloc_frame().expect("Sem frame AHCI FB");
        let ctba_phys = mem::alloc_frame().expect("Sem frame AHCI CTBA");
        core::ptr::write_bytes(clb_phys as *mut u8, 0, 4096);
        core::ptr::write_bytes(fb_phys as *mut u8, 0, 4096);
        core::ptr::write_bytes(ctba_phys as *mut u8, 0, 4096);

        mmio_write32(active_port_base + 0x00, clb_phys as u32);
        mmio_write32(active_port_base + 0x04, (clb_phys >> 32) as u32);
        mmio_write32(active_port_base + 0x08, fb_phys as u32);
        mmio_write32(active_port_base + 0x0C, (fb_phys >> 32) as u32);
        mmio_write32(active_port_base + 0x30, 0xFFFF_FFFF); // Clear PxSERR
        mmio_write32(active_port_base + 0x10, 0xFFFF_FFFF); // Clear PxIS

        start_port(active_port_base);

        let id_buf = mem::alloc_frame().expect("Sem frame AHCI Identify");
        core::ptr::write_bytes(id_buf as *mut u8, 0, 4096);
        if issue_ata_cmd(active_port_base, clb_phys, ctba_phys, ATA_CMD_IDENTIFY, 0, id_buf, false).is_err() {
            mem::free_frame(id_buf);
            return None;
        }

        let words = &*(id_buf as *const [u16; 256]);
        let model = parse_ata_model(words);
        let total_sectors = (words[100] as u64)
            | ((words[101] as u64) << 16)
            | ((words[102] as u64) << 32)
            | ((words[103] as u64) << 48);
        let rotational = words[217] != 1;
        mem::free_frame(id_buf);

        *core::ptr::addr_of_mut!(AHCI_CTRL) = Some(AhciController {
            port_base: active_port_base,
            clb_phys,
            ctba_phys,
            model,
            total_sectors,
            rotational,
        });

        let c = (&*core::ptr::addr_of!(AHCI_CTRL)).as_ref()?;
        serial_println!(
            "[TaoOS AHCI] {} ({}) | {} MB ({} setores)",
            c.model,
            if c.rotational { "HDD" } else { "SSD" },
            (c.total_sectors * 512) / (1024 * 1024),
            c.total_sectors
        );
        Some(c)
    }
}

pub fn get_info() -> Option<&'static AhciController> {
    unsafe { (&*core::ptr::addr_of!(AHCI_CTRL)).as_ref() }
}

pub fn read_lba(lba: u64, buf_phys: u64) -> Result<(), u16> {
    unsafe {
        let ctrl = (&*core::ptr::addr_of!(AHCI_CTRL)).as_ref().ok_or(0xFFFFu16)?;
        issue_ata_cmd(ctrl.port_base, ctrl.clb_phys, ctrl.ctba_phys, ATA_CMD_READ_DMA_EX, lba, buf_phys, false)
    }
}

pub fn write_lba(lba: u64, buf_phys: u64) -> Result<(), u16> {
    unsafe {
        let ctrl = (&*core::ptr::addr_of!(AHCI_CTRL)).as_ref().ok_or(0xFFFFu16)?;
        issue_ata_cmd(ctrl.port_base, ctrl.clb_phys, ctrl.ctba_phys, ATA_CMD_WRITE_DMA_EX, lba, buf_phys, true)
    }
}
