use alloc::vec::Vec;

#[repr(C, packed)]
struct RsdpDescriptor {
    signature: [u8; 8], // "RSD PTR "
    checksum: u8,
    oem_id: [u8; 6],
    revision: u8,
    rsdt_address: u32,
    // Campos ACPI 2.0+ (quando revision >= 2)
    length: u32,
    xsdt_address: u64,
    extended_checksum: u8,
    reserved: [u8; 3],
}

#[repr(C, packed)]
struct SdtHeader {
    signature: [u8; 4],
    length: u32,
    revision: u8,
    checksum: u8,
    oem_id: [u8; 6],
    oem_table_id: [u8; 8],
    oem_revision: u32,
    creator_id: u32,
    creator_revision: u32,
}

#[repr(C, packed)]
struct MadtHeader {
    sdt: SdtHeader,
    local_apic_addr: u32,
    flags: u32,
}

#[derive(Copy, Clone)]
pub struct CpuCoreInfo {
    pub processor_id: u8,
    pub apic_id: u8,
}

pub struct AcpiInfo {
    pub revision: u8,
    pub local_apic_addr: u64,
    pub ioapic_addr: u64,
    pub irq1_gsi: u32,
    pub cores: Vec<CpuCoreInfo>,
}

/// Faz o parsing das tabelas ACPI reais da máquina (RSDP -> XSDT/RSDT -> MADT)
/// para descobrir todos os núcleos de CPU (SMP), LAPIC e IOAPIC sem depender do Linux.
pub fn parse(rsdp_addr: u64) -> Option<AcpiInfo> {
    if rsdp_addr == 0 {
        return None;
    }

    unsafe {
        let rsdp = &*(rsdp_addr as *const RsdpDescriptor);
        if &rsdp.signature != b"RSD PTR " {
            return None;
        }

        let mut madt_addr: u64 = 0;

        if rsdp.revision >= 2 && rsdp.xsdt_address != 0 {
            let xsdt = &*(rsdp.xsdt_address as *const SdtHeader);
            let entries = (xsdt.length as usize - core::mem::size_of::<SdtHeader>()) / 8;
            let ptrs = (rsdp.xsdt_address as usize + core::mem::size_of::<SdtHeader>()) as *const u64;
            for i in 0..entries {
                let table_addr = core::ptr::read_unaligned(ptrs.add(i));
                if table_addr == 0 {
                    continue;
                }
                let hdr = &*(table_addr as *const SdtHeader);
                if &hdr.signature == b"APIC" {
                    madt_addr = table_addr;
                    break;
                }
            }
        } else if rsdp.rsdt_address != 0 {
            let rsdt_base = rsdp.rsdt_address as u64;
            let rsdt = &*(rsdt_base as *const SdtHeader);
            let entries = (rsdt.length as usize - core::mem::size_of::<SdtHeader>()) / 4;
            let ptrs = (rsdt_base as usize + core::mem::size_of::<SdtHeader>()) as *const u32;
            for i in 0..entries {
                let table_addr = core::ptr::read_unaligned(ptrs.add(i)) as u64;
                if table_addr == 0 {
                    continue;
                }
                let hdr = &*(table_addr as *const SdtHeader);
                if &hdr.signature == b"APIC" {
                    madt_addr = table_addr;
                    break;
                }
            }
        }

        if madt_addr == 0 {
            return None;
        }

        let madt = &*(madt_addr as *const MadtHeader);
        let mut local_apic_addr = madt.local_apic_addr as u64;
        let mut ioapic_addr = 0u64;
        let mut irq1_gsi = 1u32;
        let mut cores = Vec::new();

        let mut offset = core::mem::size_of::<MadtHeader>();
        let total_len = madt.sdt.length as usize;
        let base = madt_addr as *const u8;

        while offset + 2 <= total_len {
            let rec_type = *base.add(offset);
            let rec_len = *base.add(offset + 1) as usize;
            if rec_len < 2 || offset + rec_len > total_len {
                break;
            }

            match rec_type {
                // Type 0: Processor Local APIC
                0 if rec_len >= 8 => {
                    let proc_id = *base.add(offset + 2);
                    let apic_id = *base.add(offset + 3);
                    let flags = core::ptr::read_unaligned(base.add(offset + 4) as *const u32);
                    if (flags & 1) != 0 {
                        cores.push(CpuCoreInfo {
                            processor_id: proc_id,
                            apic_id,
                        });
                    }
                }
                // Type 1: I/O APIC
                1 if rec_len >= 12 => {
                    ioapic_addr = core::ptr::read_unaligned(base.add(offset + 4) as *const u32) as u64;
                }
                // Type 2: Interrupt Source Override (ex: IRQ -> GSI)
                2 if rec_len >= 10 => {
                    let irq_source = *base.add(offset + 3);
                    let gsi = core::ptr::read_unaligned(base.add(offset + 4) as *const u32);
                    if irq_source == 1 {
                        irq1_gsi = gsi;
                    }
                }
                // Type 5: Local APIC Address Override (64-bit)
                5 if rec_len >= 12 => {
                    local_apic_addr = core::ptr::read_unaligned(base.add(offset + 4) as *const u64);
                }
                _ => {}
            }

            offset += rec_len;
        }

        Some(AcpiInfo {
            revision: rsdp.revision,
            local_apic_addr,
            ioapic_addr,
            irq1_gsi,
            cores,
        })
    }
}
