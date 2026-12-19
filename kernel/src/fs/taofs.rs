#![allow(dead_code)]

use crate::core::mem; 
use crate::fs::storage; 
use alloc::string::String;
use alloc::vec::Vec;

const TAOFS_MAGIC: u64 = 0x5441_4F46_5331_0001; // "TAOFS1\0\1"
const SB_LBA_A: u64 = 8;
const SB_LBA_B: u64 = 16;
const DATA_START_LBA: u64 = 24;
const MAX_ENTRIES: usize = 32; // 32 * 128B = 4096B (1 página / 8 setores de 512B)

#[repr(C)]
#[derive(Copy, Clone)]
pub struct Superblock {
    pub magic: u64,
    pub generation: u64,
    pub index_lba: u64,
    pub next_free_lba: u64,
    pub entry_count: u32,
    pub reserved: u32,
    pub checksum: u64,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FsEntry {
    pub key_hash: u64,
    pub content_hash: u64,
    pub data_lba: u64,
    pub size_bytes: u32,
    pub flags: u32, // bit 0 = valid
    pub name: [u8; 96],
}

impl FsEntry {
    const fn empty() -> Self {
        Self {
            key_hash: 0,
            content_hash: 0,
            data_lba: 0,
            size_bytes: 0,
            flags: 0,
            name: [0; 96],
        }
    }

    pub fn name_str(&self) -> &str {
        let len = self.name.iter().position(|&b| b == 0).unwrap_or(self.name.len());
        core::str::from_utf8(&self.name[..len]).unwrap_or("?")
    }
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn sb_checksum(sb: &Superblock) -> u64 {
    let raw = unsafe { core::slice::from_raw_parts((sb as *const Superblock) as *const u8, 40) };
    fnv1a_64(raw)
}

fn read_superblock(lba: u64, buf_phys: u64) -> Option<Superblock> {
    let dev = storage::active_device()?;
    dev.read_lba(lba, buf_phys).ok()?;
    let sb = unsafe { core::ptr::read_unaligned(buf_phys as *const Superblock) };
    if sb.magic == TAOFS_MAGIC && sb.checksum == sb_checksum(&sb) {
        Some(sb)
    } else {
        None
    }
}

fn active_superblock(buf_phys: u64) -> Option<Superblock> {
    let a = read_superblock(SB_LBA_A, buf_phys);
    let b = read_superblock(SB_LBA_B, buf_phys);
    match (a, b) {
        (Some(sa), Some(sb)) => Some(if sa.generation >= sb.generation { sa } else { sb }),
        (Some(sa), None) => Some(sa),
        (None, Some(sb)) => Some(sb),
        (None, None) => None,
    }
}

fn write_4k_sectors(dev: &dyn storage::BlockDevice, start_lba: u64, buf_phys: u64) -> Result<(), &'static str> {
    let sec = dev.sector_size() as u64;
    let count = (4096 / sec).max(1);
    for i in 0..count {
        dev.write_lba(start_lba + i, buf_phys + i * sec)
            .map_err(|_| "Erro de escrita no disco")?;
    }
    Ok(())
}

fn read_4k_sectors(dev: &dyn storage::BlockDevice, start_lba: u64, buf_phys: u64) -> Result<(), &'static str> {
    let sec = dev.sector_size() as u64;
    let count = (4096 / sec).max(1);
    for i in 0..count {
        dev.read_lba(start_lba + i, buf_phys + i * sec)
            .map_err(|_| "Erro de leitura no disco")?;
    }
    Ok(())
}

/// Formata o dispositivo ativo com TaoFS (Superblock CoW Ping-Pong + Índice Hash O(1)).
pub fn format() -> Result<u64, &'static str> {
    let dev = storage::active_device().ok_or("Nenhum disco ativo")?;
    let buf = mem::alloc_frame().ok_or("Sem memoria")?;
    unsafe { core::ptr::write_bytes(buf as *mut u8, 0, 4096); }

    let index_lba = DATA_START_LBA;
    let res = (|| {
        write_4k_sectors(dev, index_lba, buf)?;

        let mut sb = Superblock {
            magic: TAOFS_MAGIC,
            generation: 1,
            index_lba,
            next_free_lba: DATA_START_LBA + 8,
            entry_count: 0,
            reserved: 0,
            checksum: 0,
        };
        sb.checksum = sb_checksum(&sb);

        unsafe {
            core::ptr::write_bytes(buf as *mut u8, 0, 4096);
            core::ptr::write_unaligned(buf as *mut Superblock, sb);
        }
        dev.write_lba(SB_LBA_A, buf).map_err(|_| "Erro gravando SB_A")?;

        // Limpa SB_B para evitar geração antiga em disco reutilizado
        unsafe { core::ptr::write_bytes(buf as *mut u8, 0, 4096); }
        dev.write_lba(SB_LBA_B, buf).map_err(|_| "Erro limpando SB_B")?;
        Ok(sb.generation)
    })();

    mem::free_frame(buf);
    res
}

/// Grava um objeto via Copy-on-Write:
/// 1) Nunca sobrescreve dados existentes; escreve em `next_free_lba`.
/// 2) Deduplica conteúdo se já existir outro objeto com o mesmo `content_hash`.
/// 3) Grava nova tabela de índice em CoW e só no final alterna o Superblock Ping-Pong (`gen + 1`).
pub fn put(name: &str, data: &[u8]) -> Result<(u64, u64, bool), &'static str> {
    if name.is_empty() || name.len() >= 96 || data.len() > 4096 {
        return Err("Nome ou tamanho invalido (max 4KB)");
    }
    let dev = storage::active_device().ok_or("Nenhum disco ativo")?;
    let buf = mem::alloc_frame().ok_or("Sem memoria")?;

    let res = (|| {
        let sb = active_superblock(buf).ok_or("Disco nao formatado (use 'fs format')")?;
        read_4k_sectors(dev, sb.index_lba, buf)?;

        let mut entries = [FsEntry::empty(); MAX_ENTRIES];
        unsafe {
            core::ptr::copy_nonoverlapping(buf as *const FsEntry, entries.as_mut_ptr(), MAX_ENTRIES);
        }

        let key_hash = fnv1a_64(name.as_bytes());
        let content_hash = fnv1a_64(data);

        // Deduplicação por conteúdo: se já existe bloco idêntico, reutiliza o mesmo LBA!
        let mut dedup_lba = None;
        let mut target_slot = None;
        for (i, e) in entries.iter().enumerate() {
            if (e.flags & 1) != 0 {
                if e.content_hash == content_hash && e.size_bytes as usize == data.len() {
                    dedup_lba = Some(e.data_lba);
                }
                if e.key_hash == key_hash && e.name_str() == name {
                    target_slot = Some(i);
                }
            } else if target_slot.is_none() {
                target_slot = Some(i);
            }
        }

        let slot = target_slot.ok_or("Indice TaoFS cheio")?;
        let mut next_lba = sb.next_free_lba;

        let (data_lba, deduplicated) = if let Some(existing_lba) = dedup_lba {
            (existing_lba, true)
        } else {
            let lba = next_lba;
            next_lba += 8;
            unsafe {
                core::ptr::write_bytes(buf as *mut u8, 0, 4096);
                core::ptr::copy_nonoverlapping(data.as_ptr(), buf as *mut u8, data.len());
            }
            write_4k_sectors(dev, lba, buf)?;
            (lba, false)
        };

        let mut entry = FsEntry::empty();
        entry.key_hash = key_hash;
        entry.content_hash = content_hash;
        entry.data_lba = data_lba;
        entry.size_bytes = data.len() as u32;
        entry.flags = 1;
        entry.name[..name.len()].copy_from_slice(name.as_bytes());
        entries[slot] = entry;

        // Grava nova cópia da tabela de índice (CoW!)
        let new_index_lba = next_lba;
        next_lba += 8;
        unsafe {
            core::ptr::copy_nonoverlapping(entries.as_ptr(), buf as *mut FsEntry, MAX_ENTRIES);
        }
        write_4k_sectors(dev, new_index_lba, buf)?;

        // Commit atômico no Superblock Ping-Pong alternado
        let new_gen = sb.generation + 1;
        let sb_lba = if (new_gen & 1) == 1 { SB_LBA_A } else { SB_LBA_B };
        let count = entries.iter().filter(|e| (e.flags & 1) != 0).count() as u32;
        let mut new_sb = Superblock {
            magic: TAOFS_MAGIC,
            generation: new_gen,
            index_lba: new_index_lba,
            next_free_lba: next_lba,
            entry_count: count,
            reserved: 0,
            checksum: 0,
        };
        new_sb.checksum = sb_checksum(&new_sb);

        unsafe {
            core::ptr::write_bytes(buf as *mut u8, 0, 4096);
            core::ptr::write_unaligned(buf as *mut Superblock, new_sb);
        }
        dev.write_lba(sb_lba, buf).map_err(|_| "Erro gravando Superblock")?;
        Ok((new_gen, data_lba, deduplicated))
    })();

    mem::free_frame(buf);
    res
}

/// Lê um objeto em O(1) pelo hash da chave e valida o checksum do conteúdo.
pub fn get(name: &str) -> Result<(Vec<u8>, u64), &'static str> {
    let dev = storage::active_device().ok_or("Nenhum disco ativo")?;
    let buf = mem::alloc_frame().ok_or("Sem memoria")?;

    let res = (|| {
        let sb = active_superblock(buf).ok_or("Disco nao formatado")?;
        read_4k_sectors(dev, sb.index_lba, buf)?;

        let entries = unsafe { core::slice::from_raw_parts(buf as *const FsEntry, MAX_ENTRIES) };
        let key_hash = fnv1a_64(name.as_bytes());
        let found = entries
            .iter()
            .find(|e| (e.flags & 1) != 0 && e.key_hash == key_hash && e.name_str() == name)
            .copied()
            .ok_or("Arquivo nao encontrado")?;

        read_4k_sectors(dev, found.data_lba, buf)?;
        let slice = unsafe { core::slice::from_raw_parts(buf as *const u8, found.size_bytes as usize) };
        if fnv1a_64(slice) != found.content_hash {
            return Err("Checksum corrompido!");
        }
        Ok((slice.to_vec(), found.data_lba))
    })();

    mem::free_frame(buf);
    res
}

pub struct ListedFile {
    pub name: String,
    pub size_bytes: u32,
    pub data_lba: u64,
    pub content_hash: u64,
}

pub fn list() -> Result<(u64, Vec<ListedFile>), &'static str> {
    let dev = storage::active_device().ok_or("Nenhum disco ativo")?;
    let buf = mem::alloc_frame().ok_or("Sem memoria")?;

    let res = (|| {
        let sb = active_superblock(buf).ok_or("Disco nao formatado")?;
        read_4k_sectors(dev, sb.index_lba, buf)?;
        let entries = unsafe { core::slice::from_raw_parts(buf as *const FsEntry, MAX_ENTRIES) };

        let mut out = Vec::new();
        for e in entries {
            if (e.flags & 1) != 0 {
                out.push(ListedFile {
                    name: String::from(e.name_str()),
                    size_bytes: e.size_bytes,
                    data_lba: e.data_lba,
                    content_hash: e.content_hash,
                });
            }
        }
        Ok((sb.generation, out))
    })();

    mem::free_frame(buf);
    res
}

/// Time-Travel em Disco: desativa a geração atual e volta instantaneamente para o Superblock anterior!
pub fn rollback() -> Result<u64, &'static str> {
    let dev = storage::active_device().ok_or("Nenhum disco ativo")?;
    let buf = mem::alloc_frame().ok_or("Sem memoria")?;

    let res = (|| {
        let a = read_superblock(SB_LBA_A, buf);
        let b = read_superblock(SB_LBA_B, buf);
        let (drop_lba, prev_gen) = match (a, b) {
            (Some(sa), Some(sb)) => {
                if sa.generation > sb.generation {
                    (SB_LBA_A, sb.generation)
                } else {
                    (SB_LBA_B, sa.generation)
                }
            }
            _ => return Err("Sem geracao anterior para rollback"),
        };

        unsafe { core::ptr::write_bytes(buf as *mut u8, 0, 4096); }
        dev.write_lba(drop_lba, buf).map_err(|_| "Erro no rollback")?;
        Ok(prev_gen)
    })();

    mem::free_frame(buf);
    res
}
