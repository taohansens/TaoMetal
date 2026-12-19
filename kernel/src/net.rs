#![allow(dead_code)]

use crate::{e1000, tsc};

const OUR_IP: [u8; 4] = [10, 0, 2, 15];
const GATEWAY_IP: [u8; 4] = [10, 0, 2, 2];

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

fn arp_resolve(our_mac: [u8; 6], target_ip: [u8; 4]) -> Option<[u8; 6]> {
    let mut pkt = [0u8; 42];
    pkt[0..6].copy_from_slice(&[0xFF; 6]); // Broadcast
    pkt[6..12].copy_from_slice(&our_mac);
    pkt[12..14].copy_from_slice(&0x0806u16.to_be_bytes()); // ARP

    pkt[14..16].copy_from_slice(&1u16.to_be_bytes());      // HTYPE = Ethernet
    pkt[16..18].copy_from_slice(&0x0800u16.to_be_bytes()); // PTYPE = IPv4
    pkt[18] = 6; // HLEN
    pkt[19] = 4; // PLEN
    pkt[20..22].copy_from_slice(&1u16.to_be_bytes());      // Oper = Request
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

/// Executa ARP + ICMP Echo Request/Reply real para o Gateway (`10.0.2.2`) via Intel `e1000`.
pub fn ping_gateway() -> Result<PingResult, &'static str> {
    let our_mac = e1000::mac_address().ok_or("Placa Intel e1000 nao encontrada")?;
    let gw_mac = arp_resolve(our_mac, GATEWAY_IP).ok_or("Timeout no ARP para 10.0.2.2")?;

    let payload = b"TaoOS-Metal!";
    let icmp_len = 8 + payload.len();
    let ip_len = 20 + icmp_len;
    let total_len = 14 + ip_len;

    let mut pkt = [0u8; 128];
    // Ethernet
    pkt[0..6].copy_from_slice(&gw_mac);
    pkt[6..12].copy_from_slice(&our_mac);
    pkt[12..14].copy_from_slice(&0x0800u16.to_be_bytes()); // IPv4

    // IPv4 Header
    pkt[14] = 0x45;
    pkt[16..18].copy_from_slice(&(ip_len as u16).to_be_bytes());
    pkt[18..20].copy_from_slice(&1u16.to_be_bytes()); // ID
    pkt[22] = 64; // TTL
    pkt[23] = 1;  // Protocol = ICMP
    pkt[26..30].copy_from_slice(&OUR_IP);
    pkt[30..34].copy_from_slice(&GATEWAY_IP);
    let ip_csum = internet_checksum(&pkt[14..34]);
    pkt[24..26].copy_from_slice(&ip_csum.to_be_bytes());

    // ICMP Echo Request
    pkt[34] = 8; // Echo Request
    pkt[35] = 0;
    pkt[38..40].copy_from_slice(&0x7A05u16.to_be_bytes()); // Identifier
    pkt[40..42].copy_from_slice(&1u16.to_be_bytes());      // Sequence 1
    pkt[42..42 + payload.len()].copy_from_slice(payload);
    let icmp_csum = internet_checksum(&pkt[34..34 + icmp_len]);
    pkt[36..38].copy_from_slice(&icmp_csum.to_be_bytes());

    let t0 = tsc::read_tsc();
    if !e1000::send_packet(&pkt[..total_len]) {
        return Err("Falha ao transmitir ICMP Echo Request");
    }

    let mut rx = [0u8; 1600];
    for _ in 0..10_000_000 {
        if let Some(len) = e1000::recv_packet(&mut rx) {
            if len >= 42 + payload.len()
                && rx[12] == 0x08
                && rx[13] == 0x00
                && rx[23] == 1
                && rx[26..30] == GATEWAY_IP
                && rx[34] == 0 // Echo Reply
            {
                let rtt_us = tsc::cycles_to_us(tsc::read_tsc().saturating_sub(t0));
                let payload_ok = &rx[42..42 + payload.len()] == payload;
                return Ok(PingResult {
                    gateway_mac: gw_mac,
                    rtt_us,
                    payload_ok,
                });
            }
        }
        core::hint::spin_loop();
    }
    Err("Timeout aguardando ICMP Echo Reply")
}
