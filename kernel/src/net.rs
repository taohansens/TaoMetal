#![allow(dead_code)]

use crate::{e1000, tsc};
use alloc::vec::Vec;

const OUR_IP: [u8; 4] = [10, 0, 2, 15];
const GATEWAY_IP: [u8; 4] = [10, 0, 2, 2];
const DNS_IP: [u8; 4] = [10, 0, 2, 3];

fn internet_checksum(data: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    let mut i = 0;
    while i + 1 < data.len() {
        sum += u16::from_be_bytes([data[i], data[i + 1]]) as u32;
        i += 2;
    }
    if i < data.len() {
        sum += (data[i] as u32) << 8;
    }
    while (sum >> 16) != 0 {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    !(sum as u16)
}

fn transport_checksum(src_ip: [u8; 4], dst_ip: [u8; 4], proto: u8, segment: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    for chunk in [src_ip, dst_ip] {
        sum += u16::from_be_bytes([chunk[0], chunk[1]]) as u32;
        sum += u16::from_be_bytes([chunk[2], chunk[3]]) as u32;
    }
    sum += proto as u32;
    sum += segment.len() as u32;

    let mut i = 0;
    while i + 1 < segment.len() {
        sum += u16::from_be_bytes([segment[i], segment[i + 1]]) as u32;
        i += 2;
    }
    if i < segment.len() {
        sum += (segment[i] as u32) << 8;
    }
    while (sum >> 16) != 0 {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    !(sum as u16)
}

fn build_ipv4_header(buf: &mut [u8], proto: u8, dst_ip: [u8; 4], payload_len: usize) {
    let total_len = (20 + payload_len) as u16;
    buf[0] = 0x45;
    buf[1] = 0;
    buf[2..4].copy_from_slice(&total_len.to_be_bytes());
    buf[4..6].copy_from_slice(&1u16.to_be_bytes());
    buf[6..8].copy_from_slice(&0x4000u16.to_be_bytes()); // Don't Fragment
    buf[8] = 64; // TTL
    buf[9] = proto;
    buf[10..12].copy_from_slice(&[0, 0]);
    buf[12..16].copy_from_slice(&OUR_IP);
    buf[16..20].copy_from_slice(&dst_ip);
    let csum = internet_checksum(&buf[0..20]);
    buf[10..12].copy_from_slice(&csum.to_be_bytes());
}

fn arp_resolve(our_mac: [u8; 6], target_ip: [u8; 4]) -> Option<[u8; 6]> {
    let mut pkt = [0u8; 42];
    pkt[0..6].copy_from_slice(&[0xFF; 6]);
    pkt[6..12].copy_from_slice(&our_mac);
    pkt[12..14].copy_from_slice(&0x0806u16.to_be_bytes());
    pkt[14..16].copy_from_slice(&1u16.to_be_bytes());
    pkt[16..18].copy_from_slice(&0x0800u16.to_be_bytes());
    pkt[18] = 6;
    pkt[19] = 4;
    pkt[20..22].copy_from_slice(&1u16.to_be_bytes());
    pkt[22..28].copy_from_slice(&our_mac);
    pkt[28..32].copy_from_slice(&OUR_IP);
    pkt[32..38].copy_from_slice(&[0; 6]);
    pkt[38..42].copy_from_slice(&target_ip);

    if !e1000::send_packet(&pkt) {
        return None;
    }

    let mut rx = [0u8; 1600];
    for _ in 0..5_000_000 {
        if let Some(len) = e1000::recv_packet(&mut rx) {
            if len >= 42 && rx[12] == 0x08 && rx[13] == 0x06 && rx[20] == 0 && rx[21] == 2 {
                if rx[28..32] == target_ip {
                    let mut mac = [0u8; 6];
                    mac.copy_from_slice(&rx[22..28]);
                    return Some(mac);
                }
            }
        }
        core::hint::spin_loop();
    }
    None
}

pub struct PingResult {
    pub gateway_mac: [u8; 6],
    pub rtt_us: u64,
    pub payload_ok: bool,
}

/// Executa ARP + ICMP Echo Request/Reply para o Gateway (`10.0.2.2`).
pub fn ping_gateway() -> Result<PingResult, &'static str> {
    let our_mac = e1000::mac_address().ok_or("Placa Intel e1000 nao encontrada")?;
    let gw_mac = arp_resolve(our_mac, GATEWAY_IP).ok_or("Timeout no ARP para 10.0.2.2")?;

    let payload = b"TaoOS-Metal!";
    let icmp_len = 8 + payload.len();
    let total_len = 14 + 20 + icmp_len;

    let mut pkt = [0u8; 128];
    pkt[0..6].copy_from_slice(&gw_mac);
    pkt[6..12].copy_from_slice(&our_mac);
    pkt[12..14].copy_from_slice(&0x0800u16.to_be_bytes());
    build_ipv4_header(&mut pkt[14..34], 1, GATEWAY_IP, icmp_len);

    pkt[34] = 8;
    pkt[38..40].copy_from_slice(&0x7A05u16.to_be_bytes());
    pkt[40..42].copy_from_slice(&1u16.to_be_bytes());
    pkt[42..42 + payload.len()].copy_from_slice(payload);
    let icmp_csum = internet_checksum(&pkt[34..34 + icmp_len]);
    pkt[36..38].copy_from_slice(&icmp_csum.to_be_bytes());

    let t0 = tsc::read_tsc();
    if !e1000::send_packet(&pkt[..total_len]) {
        return Err("Falha ao transmitir ICMP");
    }

    let mut rx = [0u8; 1600];
    for _ in 0..10_000_000 {
        if let Some(len) = e1000::recv_packet(&mut rx) {
            if len >= 42 + payload.len()
                && rx[12] == 0x08
                && rx[13] == 0x00
                && rx[23] == 1
                && rx[26..30] == GATEWAY_IP
                && rx[34] == 0
            {
                let rtt_us = tsc::cycles_to_us(tsc::read_tsc().saturating_sub(t0));
                return Ok(PingResult {
                    gateway_mac: gw_mac,
                    rtt_us,
                    payload_ok: &rx[42..42 + payload.len()] == payload,
                });
            }
        }
        core::hint::spin_loop();
    }
    Err("Timeout aguardando ICMP Echo Reply")
}

/// Resolve um domínio via UDP porta 53 (`10.0.2.3`) retornando o IPv4 e o tempo em microssegundos.
pub fn resolve_dns(domain: &str) -> Result<([u8; 4], u64), &'static str> {
    if domain.is_empty() || domain.len() > 128 {
        return Err("Dominio invalido");
    }
    let our_mac = e1000::mac_address().ok_or("Placa e1000 nao encontrada")?;
    let gw_mac = arp_resolve(our_mac, GATEWAY_IP).ok_or("Timeout no ARP")?;

    let mut dns_q = Vec::with_capacity(64);
    dns_q.extend_from_slice(&[0x7A, 0x05]); // TXID
    dns_q.extend_from_slice(&[0x01, 0x00]); // Standard query, Recursion Desired
    dns_q.extend_from_slice(&[0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]); // QD=1

    for label in domain.split('.') {
        if label.is_empty() || label.len() > 63 {
            return Err("Label DNS invalida");
        }
        dns_q.push(label.len() as u8);
        dns_q.extend_from_slice(label.as_bytes());
    }
    dns_q.push(0);
    dns_q.extend_from_slice(&[0x00, 0x01, 0x00, 0x01]); // QTYPE=A, QCLASS=IN

    let udp_len = 8 + dns_q.len();
    let total_len = 14 + 20 + udp_len;
    let mut pkt = [0u8; 512];

    pkt[0..6].copy_from_slice(&gw_mac);
    pkt[6..12].copy_from_slice(&our_mac);
    pkt[12..14].copy_from_slice(&0x0800u16.to_be_bytes());
    build_ipv4_header(&mut pkt[14..34], 17, DNS_IP, udp_len);

    pkt[34..36].copy_from_slice(&40053u16.to_be_bytes()); // Src port
    pkt[36..38].copy_from_slice(&53u16.to_be_bytes());    // Dst port = DNS
    pkt[38..40].copy_from_slice(&(udp_len as u16).to_be_bytes());
    pkt[42..42 + dns_q.len()].copy_from_slice(&dns_q);
    let udp_csum = transport_checksum(OUR_IP, DNS_IP, 17, &pkt[34..34 + udp_len]);
    pkt[40..42].copy_from_slice(&udp_csum.to_be_bytes());

    let t0 = tsc::read_tsc();
    if !e1000::send_packet(&pkt[..total_len]) {
        return Err("Falha ao enviar DNS UDP");
    }

    let mut rx = [0u8; 1600];
    for _ in 0..20_000_000 {
        if let Some(len) = e1000::recv_packet(&mut rx) {
            if len >= 42 + 12
                && rx[12] == 0x08
                && rx[13] == 0x00
                && rx[23] == 17
                && rx[34..36] == 53u16.to_be_bytes()
                && rx[42..44] == [0x7A, 0x05]
            {
                let dns = &rx[42..len];
                let ancount = u16::from_be_bytes([dns[6], dns[7]]);
                if ancount == 0 {
                    return Err("DNS sem registros A");
                }
                // Pula Question section (12 + qname + 4)
                let mut pos = 12;
                while pos < dns.len() && dns[pos] != 0 {
                    pos += 1 + (dns[pos] as usize);
                }
                pos += 5; // null + QTYPE(2) + QCLASS(2)
                for _ in 0..ancount {
                    if pos + 12 > dns.len() {
                        break;
                    }
                    if (dns[pos] & 0xC0) == 0xC0 {
                        pos += 2;
                    } else {
                        while pos < dns.len() && dns[pos] != 0 {
                            pos += 1 + (dns[pos] as usize);
                        }
                        pos += 1;
                    }
                    if pos + 10 > dns.len() {
                        break;
                    }
                    let rtype = u16::from_be_bytes([dns[pos], dns[pos + 1]]);
                    let rdlen = u16::from_be_bytes([dns[pos + 8], dns[pos + 9]]) as usize;
                    pos += 10;
                    if rtype == 1 && rdlen == 4 && pos + 4 <= dns.len() {
                        let rtt_us = tsc::cycles_to_us(tsc::read_tsc().saturating_sub(t0));
                        return Ok(([dns[pos], dns[pos + 1], dns[pos + 2], dns[pos + 3]], rtt_us));
                    }
                    pos += rdlen;
                }
                return Err("Nenhum IPv4 encontrado");
            }
        }
        core::hint::spin_loop();
    }
    Err("Timeout na consulta DNS")
}
