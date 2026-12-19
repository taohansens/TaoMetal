#![allow(dead_code)]

use crate::core::mem; 
use crate::arch::paging; 
use crate::drivers::pci; 
use core::sync::atomic::{fence, Ordering};

const RING_SIZE: usize = 32;

#[repr(C, packed)]
#[derive(Copy, Clone, Default)]
struct E1000RxDesc {
    addr: u64,
    length: u16,
    checksum: u16,
    status: u8,
    errors: u8,
    special: u16,
}

#[repr(C, packed)]
#[derive(Copy, Clone, Default)]
struct E1000TxDesc {
    addr: u64,
    length: u16,
    cso: u8,
    cmd: u8,
    status: u8,
    css: u8,
    special: u16,
}

pub struct E1000Device {
    bar0: u64,
    pub mac: [u8; 6],
    rx_descs: u64,
    rx_bufs: [u64; RING_SIZE],
    rx_cur: usize,
    tx_descs: u64,
    tx_bufs: [u64; RING_SIZE],
    tx_cur: usize,
}

static mut NIC: Option<E1000Device> = None;

#[inline]
unsafe fn mmio_read32(base: u64, reg: u64) -> u32 {
    core::ptr::read_volatile((base + reg) as *const u32)
}

#[inline]
unsafe fn mmio_write32(base: u64, reg: u64, val: u32) {
    core::ptr::write_volatile((base + reg) as *mut u32, val);
}

/// Descobre e inicializa a placa de rede Intel `e1000` (`8086:100E`) com anéis RX/TX DMA.
pub fn init() -> Option<[u8; 6]> {
    let devs = pci::scan_bus();
    let dev = devs
        .into_iter()
        .find(|d| d.vendor_id == 0x8086 && d.class_code == 0x02 && d.subclass == 0x00)?;

    unsafe {
        let cmd = pci::pci_read32(dev.bus, dev.dev, dev.func, 0x04);
        pci::pci_write32(dev.bus, dev.dev, dev.func, 0x04, cmd | 0x6); // Mem + Bus Master

        let bar0_lo = pci::pci_read32(dev.bus, dev.dev, dev.func, 0x10) as u64;
        let is_64 = (bar0_lo & 0x6) == 0x4;
        let bar0_hi = if is_64 {
            pci::pci_read32(dev.bus, dev.dev, dev.func, 0x14) as u64
        } else {
            0
        };
        let bar0 = (bar0_lo & !0xFu64) | (bar0_hi << 32);
        if bar0 == 0 {
            return None;
        }
        paging::ensure_mmio_mapped(bar0);

        // Reset e Link Up
        mmio_write32(bar0, 0x00D8, 0xFFFF_FFFF); // IMC: mascara IRQs (usamos polling determinístico)
        let ctrl = mmio_read32(bar0, 0x0000);
        mmio_write32(bar0, 0x0000, ctrl | (1 << 26)); // CTRL.RST
        for _ in 0..100_000 {
            if (mmio_read32(bar0, 0x0000) & (1 << 26)) == 0 {
                break;
            }
            core::hint::spin_loop();
        }
        mmio_write32(bar0, 0x00D8, 0xFFFF_FFFF);
        let _ = mmio_read32(bar0, 0x00C0); // Clear ICR
        mmio_write32(bar0, 0x0000, (1 << 6) | (1 << 5)); // SLU | ASDE

        // Lê MAC de RAL0 (0x5400) e RAH0 (0x5404)
        let ral = mmio_read32(bar0, 0x5400);
        let rah = mmio_read32(bar0, 0x5404);
        let mac = [
            (ral & 0xFF) as u8,
            ((ral >> 8) & 0xFF) as u8,
            ((ral >> 16) & 0xFF) as u8,
            ((ral >> 24) & 0xFF) as u8,
            (rah & 0xFF) as u8,
            ((rah >> 8) & 0xFF) as u8,
        ];

        // Configura RX Ring (32 descritores)
        let rx_descs = mem::alloc_frame().expect("Sem frame e1000 RX descs");
        core::ptr::write_bytes(rx_descs as *mut u8, 0, 4096);
        let mut rx_bufs = [0u64; RING_SIZE];
        let rx_ring = rx_descs as *mut E1000RxDesc;
        for i in 0..RING_SIZE {
            let buf = mem::alloc_frame().expect("Sem frame e1000 RX buf");
            rx_bufs[i] = buf;
            core::ptr::write_volatile(
                rx_ring.add(i),
                E1000RxDesc {
                    addr: buf,
                    ..Default::default()
                },
            );
        }
        mmio_write32(bar0, 0x2800, rx_descs as u32);
        mmio_write32(bar0, 0x2804, (rx_descs >> 32) as u32);
        mmio_write32(bar0, 0x2808, (RING_SIZE * 16) as u32);
        mmio_write32(bar0, 0x2810, 0);
        mmio_write32(bar0, 0x2818, (RING_SIZE - 1) as u32);
        mmio_write32(bar0, 0x0100, (1 << 1) | (1 << 3) | (1 << 4) | (1 << 15) | (1 << 26));

        // Configura TX Ring (32 descritores)
        let tx_descs = mem::alloc_frame().expect("Sem frame e1000 TX descs");
        core::ptr::write_bytes(tx_descs as *mut u8, 0, 4096);
        let mut tx_bufs = [0u64; RING_SIZE];
        let tx_ring = tx_descs as *mut E1000TxDesc;
        for i in 0..RING_SIZE {
            let buf = mem::alloc_frame().expect("Sem frame e1000 TX buf");
            tx_bufs[i] = buf;
            core::ptr::write_volatile(
                tx_ring.add(i),
                E1000TxDesc {
                    addr: buf,
                    status: 1, // DD=1 inicial
                    ..Default::default()
                },
            );
        }
        mmio_write32(bar0, 0x3800, tx_descs as u32);
        mmio_write32(bar0, 0x3804, (tx_descs >> 32) as u32);
        mmio_write32(bar0, 0x3808, (RING_SIZE * 16) as u32);
        mmio_write32(bar0, 0x3810, 0);
        mmio_write32(bar0, 0x3818, 0);
        mmio_write32(bar0, 0x0400, (1 << 1) | (1 << 3) | (0x10 << 4) | (0x40 << 12));
        mmio_write32(bar0, 0x0410, 0x0060_200A); // TIPG

        *core::ptr::addr_of_mut!(NIC) = Some(E1000Device {
            bar0,
            mac,
            rx_descs,
            rx_bufs,
            rx_cur: 0,
            tx_descs,
            tx_bufs,
            tx_cur: 0,
        });

        serial_println!(
            "[TaoOS Net] Intel e1000 inicializado! MAC {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
            mac[0], mac[1], mac[2], mac[3], mac[4], mac[5]
        );
        Some(mac)
    }
}

pub fn mac_address() -> Option<[u8; 6]> {
    unsafe { (&*core::ptr::addr_of!(NIC)).as_ref().map(|n| n.mac) }
}

pub fn send_packet(data: &[u8]) -> bool {
    if data.is_empty() || data.len() > 1514 {
        return false;
    }
    unsafe {
        let nic = match (&mut *core::ptr::addr_of_mut!(NIC)).as_mut() {
            Some(n) => n,
            None => return false,
        };
        let idx = nic.tx_cur;
        let buf = nic.tx_bufs[idx];
        core::ptr::copy_nonoverlapping(data.as_ptr(), buf as *mut u8, data.len());

        let desc_ptr = (nic.tx_descs as *mut E1000TxDesc).add(idx);
        core::ptr::write_volatile(
            desc_ptr,
            E1000TxDesc {
                addr: buf,
                length: data.len() as u16,
                cso: 0,
                cmd: (1 << 0) | (1 << 1) | (1 << 3), // EOP | IFCS | RS
                status: 0,
                css: 0,
                special: 0,
            },
        );
        fence(Ordering::SeqCst);

        nic.tx_cur = (idx + 1) % RING_SIZE;
        mmio_write32(nic.bar0, 0x3818, nic.tx_cur as u32); // TDT

        for _ in 0..1_000_000 {
            let st = core::ptr::read_volatile(&(*desc_ptr).status);
            if (st & 1) != 0 {
                return true;
            }
            core::hint::spin_loop();
        }
        false
    }
}

pub fn recv_packet(out: &mut [u8]) -> Option<usize> {
    unsafe {
        let nic = (&mut *core::ptr::addr_of_mut!(NIC)).as_mut()?;
        let idx = nic.rx_cur;
        let desc_ptr = (nic.rx_descs as *mut E1000RxDesc).add(idx);
        let desc = core::ptr::read_volatile(desc_ptr);
        if (desc.status & 1) == 0 {
            return None;
        }

        let len = (desc.length as usize).min(out.len());
        core::ptr::copy_nonoverlapping(nic.rx_bufs[idx] as *const u8, out.as_mut_ptr(), len);

        // Recicla descritor para o hardware
        core::ptr::write_volatile(
            desc_ptr,
            E1000RxDesc {
                addr: nic.rx_bufs[idx],
                ..Default::default()
            },
        );
        nic.rx_cur = (idx + 1) % RING_SIZE;
        mmio_write32(nic.bar0, 0x2818, idx as u32); // RDT
        Some(len)
    }
}
