#![allow(dead_code)]

use crate::fs::taofs; 
use crate::arch::tsc; 
use alloc::vec;
use core::mem::size_of;

const TYPED_MAGIC: u64 = 0x5459_5045_4431_0001; // "TYPED1\0\1"

pub trait TypedRecord: Sized + Copy {
    const SCHEMA_HASH: u64;
}

#[repr(C)]
#[derive(Copy, Clone)]
struct TypedHeader {
    magic: u64,
    schema_hash: u64,
    payload_size: u32,
    reserved: u32,
}

/// Exemplo de struct persistida sem parser (layout `#[repr(C)]` direto em disco via DMA/TaoFS).
#[repr(C)]
#[derive(Copy, Clone)]
pub struct KernelProfile {
    pub boot_count: u64,
    pub cpu_mhz: u64,
    pub ram_mb: u64,
    pub label: [u8; 32],
}

impl TypedRecord for KernelProfile {
    const SCHEMA_HASH: u64 = 0x9E37_79B9_5052_4F46; // "PROF" schema tag
}

impl KernelProfile {
    pub fn label_str(&self) -> &str {
        let len = self.label.iter().position(|&b| b == 0).unwrap_or(self.label.len());
        core::str::from_utf8(&self.label[..len]).unwrap_or("?")
    }
}

/// Grava qualquer struct `T: TypedRecord` direto no TaoFS sem serialização de texto.
pub fn save_typed<T: TypedRecord>(name: &str, value: &T) -> Result<(u64, u64), &'static str> {
    let hdr_size = size_of::<TypedHeader>();
    let val_size = size_of::<T>();
    let total = hdr_size + val_size;
    if total > 4096 {
        return Err("Struct excede 4KB");
    }

    let hdr = TypedHeader {
        magic: TYPED_MAGIC,
        schema_hash: T::SCHEMA_HASH,
        payload_size: val_size as u32,
        reserved: 0,
    };

    let mut buf = vec![0u8; total];
    unsafe {
        core::ptr::copy_nonoverlapping((&hdr as *const TypedHeader) as *const u8, buf.as_mut_ptr(), hdr_size);
        core::ptr::copy_nonoverlapping((value as *const T) as *const u8, buf.as_mut_ptr().add(hdr_size), val_size);
    }
    let (gen, lba, _) = taofs::put(name, &buf)?;
    Ok((gen, lba))
}

/// Carrega uma struct `T: TypedRecord` direto do TaoFS validando `SCHEMA_HASH` em O(1) (0 ciclos de parse!).
pub fn load_typed<T: TypedRecord>(name: &str) -> Result<(T, u64, u64), &'static str> {
    let t0 = tsc::read_tsc();
    let (bytes, lba) = taofs::get(name)?;
    let hdr_size = size_of::<TypedHeader>();
    let val_size = size_of::<T>();
    if bytes.len() < hdr_size + val_size {
        return Err("Objeto truncado");
    }

    let hdr = unsafe { core::ptr::read_unaligned(bytes.as_ptr() as *const TypedHeader) };
    if hdr.magic != TYPED_MAGIC || hdr.schema_hash != T::SCHEMA_HASH || hdr.payload_size as usize != val_size {
        return Err("Schema incompatível!");
    }

    let val = unsafe { core::ptr::read_unaligned(bytes.as_ptr().add(hdr_size) as *const T) };
    let load_us = tsc::cycles_to_us(tsc::read_tsc().saturating_sub(t0));
    Ok((val, lba, load_us))
}
