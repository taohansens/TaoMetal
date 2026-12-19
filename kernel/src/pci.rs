use alloc::vec::Vec;
use core::arch::asm;

const PCI_CONFIG_ADDR: u16 = 0xCF8;
const PCI_CONFIG_DATA: u16 = 0xCFC;

#[inline]
unsafe fn outl(port: u16, val: u32) {
    asm!("out dx, eax", in("dx") port, in("eax") val, options(nomem, nostack, preserves_flags));
}

#[inline]
unsafe fn inl(port: u16) -> u32 {
    let val: u32;
    asm!("in eax, dx", out("eax") val, in("dx") port, options(nomem, nostack, preserves_flags));
    val
}

pub unsafe fn pci_read32(bus: u8, dev: u8, func: u8, offset: u8) -> u32 {
    let addr = 0x8000_0000u32
        | ((bus as u32) << 16)
        | ((dev as u32) << 11)
        | ((func as u32) << 8)
        | ((offset as u32) & 0xFC);
    outl(PCI_CONFIG_ADDR, addr);
    inl(PCI_CONFIG_DATA)
}

pub unsafe fn pci_write32(bus: u8, dev: u8, func: u8, offset: u8, val: u32) {
    let addr = 0x8000_0000u32
        | ((bus as u32) << 16)
        | ((dev as u32) << 11)
        | ((func as u32) << 8)
        | ((offset as u32) & 0xFC);
    outl(PCI_CONFIG_ADDR, addr);
    outl(PCI_CONFIG_DATA, val);
}

#[derive(Copy, Clone)]
pub struct PciDevice {
    pub bus: u8,
    pub dev: u8,
    pub func: u8,
    pub vendor_id: u16,
    pub device_id: u16,
    pub class_code: u8,
    pub subclass: u8,
    pub prog_if: u8,
}

impl PciDevice {
    pub fn class_name(&self) -> &'static str {
        match (self.class_code, self.subclass, self.prog_if) {
            (0x01, 0x06, _) => "SATA/AHCI",
            (0x01, 0x08, _) => "NVME SSD",
            (0x01, _, _) => "STORAGE",
            (0x02, 0x00, _) => "ETHERNET NIC",
            (0x02, _, _) => "NETWORK",
            (0x03, 0x00, _) => "VGA/GPU",
            (0x03, _, _) => "DISPLAY",
            (0x04, _, _) => "MULTIMEDIA",
            (0x06, 0x00, _) => "HOST BRIDGE",
            (0x06, 0x01, _) => "ISA BRIDGE",
            (0x06, 0x04, _) => "PCI BRIDGE",
            (0x06, _, _) => "BRIDGE",
            (0x0C, 0x03, 0x30) => "USB XHCI",
            (0x0C, 0x03, _) => "USB CTRL",
            (0x0C, 0x05, _) => "SMBUS",
            _ => "PCI DEVICE",
        }
    }
}

pub fn scan_bus() -> Vec<PciDevice> {
    let mut devices = Vec::new();
    unsafe {
        for bus in 0..=255u8 {
            for dev in 0..32u8 {
                let id = pci_read32(bus, dev, 0, 0x00);
                let vendor = (id & 0xFFFF) as u16;
                if vendor == 0xFFFF {
                    continue;
                }

                let header_type = ((pci_read32(bus, dev, 0, 0x0C) >> 16) & 0xFF) as u8;
                let max_func = if (header_type & 0x80) != 0 { 8 } else { 1 };

                for func in 0..max_func {
                    let f_id = pci_read32(bus, dev, func, 0x00);
                    let f_vendor = (f_id & 0xFFFF) as u16;
                    if f_vendor == 0xFFFF {
                        continue;
                    }
                    let f_device = (f_id >> 16) as u16;
                    let class_reg = pci_read32(bus, dev, func, 0x08);
                    let class_code = ((class_reg >> 24) & 0xFF) as u8;
                    let subclass = ((class_reg >> 16) & 0xFF) as u8;
                    let prog_if = ((class_reg >> 8) & 0xFF) as u8;

                    devices.push(PciDevice {
                        bus,
                        dev,
                        func,
                        vendor_id: f_vendor,
                        device_id: f_device,
                        class_code,
                        subclass,
                        prog_if,
                    });
                }
            }
        }
    }
    devices
}
