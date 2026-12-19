#![allow(dead_code)]

use crate::drivers::ahci; 
use crate::drivers::nvme; 
use core::sync::atomic::{AtomicU8, Ordering};

pub trait BlockDevice {
    fn name(&self) -> &str;
    fn sector_size(&self) -> u32;
    fn total_sectors(&self) -> u64;
    fn is_rotational(&self) -> bool;
    fn read_lba(&self, lba: u64, buf_phys: u64) -> Result<(), u16>;
    fn write_lba(&self, lba: u64, buf_phys: u64) -> Result<(), u16>;
}

pub struct NvmeBlockDevice;
pub struct AhciBlockDevice;

impl BlockDevice for NvmeBlockDevice {
    fn name(&self) -> &str {
        nvme::get_info().map(|n| n.model.as_str()).unwrap_or("NVMe")
    }

    fn sector_size(&self) -> u32 {
        nvme::get_info().map(|n| n.sector_size).unwrap_or(512)
    }

    fn total_sectors(&self) -> u64 {
        nvme::get_info().map(|n| n.total_sectors).unwrap_or(0)
    }

    fn is_rotational(&self) -> bool {
        false
    }

    fn read_lba(&self, lba: u64, buf_phys: u64) -> Result<(), u16> {
        nvme::read_lba(lba, buf_phys)
    }

    fn write_lba(&self, lba: u64, buf_phys: u64) -> Result<(), u16> {
        nvme::write_lba(lba, buf_phys)
    }
}

impl BlockDevice for AhciBlockDevice {
    fn name(&self) -> &str {
        ahci::get_info().map(|a| a.model.as_str()).unwrap_or("SATA AHCI")
    }

    fn sector_size(&self) -> u32 {
        512
    }

    fn total_sectors(&self) -> u64 {
        ahci::get_info().map(|a| a.total_sectors).unwrap_or(0)
    }

    fn is_rotational(&self) -> bool {
        ahci::get_info().map(|a| a.rotational).unwrap_or(true)
    }

    fn read_lba(&self, lba: u64, buf_phys: u64) -> Result<(), u16> {
        ahci::read_lba(lba, buf_phys)
    }

    fn write_lba(&self, lba: u64, buf_phys: u64) -> Result<(), u16> {
        ahci::write_lba(lba, buf_phys)
    }
}

static NVME_DEV: NvmeBlockDevice = NvmeBlockDevice;
static AHCI_DEV: AhciBlockDevice = AhciBlockDevice;
static ACTIVE_KIND: AtomicU8 = AtomicU8::new(0); // 0 = auto (NVMe->AHCI), 1 = NVMe, 2 = AHCI

pub fn select_device(kind: u8) {
    ACTIVE_KIND.store(kind, Ordering::Release);
}

/// Retorna o dispositivo de bloco ativo (NVMe ou SATA/AHCI HDD/SSD).
pub fn active_device() -> Option<&'static dyn BlockDevice> {
    match ACTIVE_KIND.load(Ordering::Acquire) {
        1 if nvme::get_info().is_some() => Some(&NVME_DEV),
        2 if ahci::get_info().is_some() => Some(&AHCI_DEV),
        _ => {
            if nvme::get_info().is_some() {
                Some(&NVME_DEV)
            } else if ahci::get_info().is_some() {
                Some(&AHCI_DEV)
            } else {
                None
            }
        }
    }
}
