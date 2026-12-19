#![allow(dead_code)]

use crate::drivers::e1000; 
use crate::arch::entropy; 
use crate::drivers::keyboard; 
use crate::arch::tsc; 
use alloc::format;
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

    for _attempt in 0..3 {
        if !e1000::send_packet(&pkt) {
            return None;
        }

        let t0 = tsc::read_tsc();
        let mut rx = [0u8; 1600];
        while tsc::cycles_to_us(tsc::read_tsc().saturating_sub(t0)) < 500_000 {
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

struct TcpSession {
    cli_mac: [u8; 6],
    cli_ip: [u8; 4],
    cli_port: u16,
    seq_base: u32,
    ack_num: u32,
}

static mut LAST_TCP_SESSION: TcpSession = TcpSession {
    cli_mac: [0; 6],
    cli_ip: [0; 4],
    cli_port: 0,
    seq_base: 0x1000_0000,
    ack_num: 0,
};

fn handle_arp_and_icmp_reply(our_mac: [u8; 6], rx: &[u8]) {
    if rx.len() >= 42 && rx[12] == 0x08 && rx[13] == 0x06 && rx[20] == 0 && rx[21] == 1 {
        if rx[38..42] == OUR_IP {
            let mut reply = [0u8; 42];
            reply[0..6].copy_from_slice(&rx[6..12]);
            reply[6..12].copy_from_slice(&our_mac);
            reply[12..14].copy_from_slice(&0x0806u16.to_be_bytes());
            reply[14..16].copy_from_slice(&1u16.to_be_bytes());
            reply[16..18].copy_from_slice(&0x0800u16.to_be_bytes());
            reply[18] = 6;
            reply[19] = 4;
            reply[20..22].copy_from_slice(&2u16.to_be_bytes());
            reply[22..28].copy_from_slice(&our_mac);
            reply[28..32].copy_from_slice(&OUR_IP);
            reply[32..38].copy_from_slice(&rx[22..28]);
            reply[38..42].copy_from_slice(&rx[28..32]);
            let _ = e1000::send_packet(&reply);
        }
    } else if rx.len() >= 42
        && rx[12] == 0x08
        && rx[13] == 0x00
        && rx[23] == 1
        && rx[30..34] == OUR_IP
        && rx[34] == 8
    {
        let mut reply = [0u8; 1600];
        let copy_len = rx.len().min(reply.len());
        reply[..copy_len].copy_from_slice(&rx[..copy_len]);
        reply[0..6].copy_from_slice(&rx[6..12]);
        reply[6..12].copy_from_slice(&our_mac);
        reply[26..30].copy_from_slice(&OUR_IP);
        reply[30..34].copy_from_slice(&rx[26..30]);
        reply[24..26].copy_from_slice(&[0, 0]);
        let ip_csum = internet_checksum(&reply[14..34]);
        reply[24..26].copy_from_slice(&ip_csum.to_be_bytes());

        reply[34] = 0;
        reply[36..38].copy_from_slice(&[0, 0]);
        let icmp_csum = internet_checksum(&reply[34..copy_len]);
        reply[36..38].copy_from_slice(&icmp_csum.to_be_bytes());
        let _ = e1000::send_packet(&reply[..copy_len]);
    }
}

fn send_tcp_segment(
    our_mac: [u8; 6],
    dst_mac: [u8; 6],
    dst_ip: [u8; 4],
    src_port: u16,
    dst_port: u16,
    seq: u32,
    ack: u32,
    flags: u8,
    payload: &[u8],
) {
    let tcp_len = 20 + payload.len();
    let total_len = 14 + 20 + tcp_len;
    let mut pkt = [0u8; 1600];

    pkt[0..6].copy_from_slice(&dst_mac);
    pkt[6..12].copy_from_slice(&our_mac);
    pkt[12..14].copy_from_slice(&0x0800u16.to_be_bytes());
    build_ipv4_header(&mut pkt[14..34], 6, dst_ip, tcp_len);

    let tcp = &mut pkt[34..34 + tcp_len];
    tcp[0..2].copy_from_slice(&src_port.to_be_bytes());
    tcp[2..4].copy_from_slice(&dst_port.to_be_bytes());
    tcp[4..8].copy_from_slice(&seq.to_be_bytes());
    tcp[8..12].copy_from_slice(&ack.to_be_bytes());
    tcp[12] = 5 << 4;
    tcp[13] = flags;
    tcp[14..16].copy_from_slice(&65535u16.to_be_bytes());
    tcp[20..20 + payload.len()].copy_from_slice(payload);

    let csum = transport_checksum(OUR_IP, dst_ip, 6, tcp);
    tcp[16..18].copy_from_slice(&csum.to_be_bytes());
    let _ = e1000::send_packet(&pkt[..total_len]);
}

/// Primitiva de transporte TCP (Ring 0): aceita conexão na porta 80 e entrega o payload
/// para o serviço em Ring 3. Retorna `0` se o usuário pressionar uma tecla para sair.
pub fn tcp_accept_payload(out: &mut [u8]) -> usize {
    let our_mac = match e1000::mac_address() {
        Some(m) => m,
        None => return 0,
    };
    let mut rx = [0u8; 1600];
    loop {
        if keyboard::pop_char().is_some() {
            return 0;
        }
        if let Some(len) = e1000::recv_packet(&mut rx) {
            handle_arp_and_icmp_reply(our_mac, &rx[..len]);
            if len >= 54 && rx[12] == 0x08 && rx[13] == 0x00 && rx[23] == 6 && rx[30..34] == OUR_IP {
                let dst_port = u16::from_be_bytes([rx[36], rx[37]]);
                if dst_port != 80 {
                    continue;
                }
                let mut cli_mac = [0u8; 6];
                cli_mac.copy_from_slice(&rx[6..12]);
                let mut cli_ip = [0u8; 4];
                cli_ip.copy_from_slice(&rx[26..30]);
                let cli_port = u16::from_be_bytes([rx[34], rx[35]]);
                let cli_seq = u32::from_be_bytes([rx[38], rx[39], rx[40], rx[41]]);
                let tcp_hdr_len = ((rx[46] >> 4) as usize) * 4;
                let flags = rx[47];
                let ip_total = u16::from_be_bytes([rx[16], rx[17]]) as usize;
                let payload_start = 34 + tcp_hdr_len;
                let payload_end = (14 + ip_total).min(len);

                unsafe {
                    let sess = &mut *core::ptr::addr_of_mut!(LAST_TCP_SESSION);
                    if (flags & 0x02) != 0 {
                        sess.seq_base = sess.seq_base.wrapping_add(0x10000);
                        send_tcp_segment(our_mac, cli_mac, cli_ip, 80, cli_port, sess.seq_base, cli_seq.wrapping_add(1), 0x12, &[]);
                    } else if payload_end > payload_start {
                        let plen = (payload_end - payload_start).min(out.len());
                        out[..plen].copy_from_slice(&rx[payload_start..payload_start + plen]);
                        sess.cli_mac = cli_mac;
                        sess.cli_ip = cli_ip;
                        sess.cli_port = cli_port;
                        sess.ack_num = cli_seq.wrapping_add((payload_end - payload_start) as u32);
                        return plen;
                    } else if (flags & 0x01) != 0 {
                        send_tcp_segment(our_mac, cli_mac, cli_ip, 80, cli_port, sess.seq_base.wrapping_add(1), cli_seq.wrapping_add(1), 0x10, &[]);
                    }
                }
            }
        } else {
            core::hint::spin_loop();
        }
    }
}

/// Envia resposta gerada em Ring 3 pela conexão TCP ativa e fecha com FIN+ACK.
pub fn tcp_reply_and_close(payload: &[u8]) -> bool {
    let our_mac = match e1000::mac_address() {
        Some(m) => m,
        None => return false,
    };
    unsafe {
        let sess = &*core::ptr::addr_of!(LAST_TCP_SESSION);
        if sess.cli_port == 0 {
            return false;
        }
        send_tcp_segment(
            our_mac,
            sess.cli_mac,
            sess.cli_ip,
            80,
            sess.cli_port,
            sess.seq_base.wrapping_add(1),
            sess.ack_num,
            0x19, // PSH | ACK | FIN
            payload,
        );
        true
    }
}

pub struct TcpClient {
    our_mac: [u8; 6],
    gw_mac: [u8; 6],
    dst_ip: [u8; 4],
    src_port: u16,
    dst_port: u16,
    seq: u32,
    ack: u32,
    rx_pending: Vec<u8>,
    eof: bool,
}

impl TcpClient {
    pub fn connect(dst_ip: [u8; 4], dst_port: u16) -> Result<Self, &'static str> {
        let our_mac = e1000::mac_address().ok_or("Placa e1000 nao encontrada")?;
        let gw_mac = arp_resolve(our_mac, GATEWAY_IP).ok_or("Timeout no ARP")?;
        let rand = entropy::random_u64();
        let src_port = 49152 + ((rand & 0x3FFF) as u16);
        let mut seq = (rand >> 16) as u32;

        // 1. Envia SYN
        send_tcp_segment(our_mac, gw_mac, dst_ip, src_port, dst_port, seq, 0, 0x02, &[]);
        seq = seq.wrapping_add(1);

        // 2. Aguarda SYN+ACK
        let mut rx = [0u8; 1600];
        let mut ack = 0u32;
        let mut connected = false;
        for _ in 0..25_000_000 {
            if let Some(len) = e1000::recv_packet(&mut rx) {
                if len >= 54
                    && rx[12] == 0x08
                    && rx[13] == 0x00
                    && rx[23] == 6
                    && rx[26..30] == dst_ip
                    && u16::from_be_bytes([rx[34], rx[35]]) == dst_port
                    && u16::from_be_bytes([rx[36], rx[37]]) == src_port
                    && (rx[47] & 0x12) == 0x12
                {
                    let srv_seq = u32::from_be_bytes([rx[38], rx[39], rx[40], rx[41]]);
                    ack = srv_seq.wrapping_add(1);
                    connected = true;
                    break;
                }
            }
            core::hint::spin_loop();
        }
        if !connected {
            return Err("Timeout no handshake TCP SYN-ACK");
        }

        // 3. Envia ACK final do handshake
        send_tcp_segment(our_mac, gw_mac, dst_ip, src_port, dst_port, seq, ack, 0x10, &[]);
        Ok(Self {
            our_mac,
            gw_mac,
            dst_ip,
            src_port,
            dst_port,
            seq,
            ack,
            rx_pending: Vec::new(),
            eof: false,
        })
    }

    pub fn send(&mut self, data: &[u8]) {
        send_tcp_segment(
            self.our_mac,
            self.gw_mac,
            self.dst_ip,
            self.src_port,
            self.dst_port,
            self.seq,
            self.ack,
            0x18, // PSH | ACK
            data,
        );
        self.seq = self.seq.wrapping_add(data.len() as u32);
    }

    pub fn recv_all(&mut self, max_bytes: usize) -> Vec<u8> {
        let mut out = Vec::new();
        let mut rx = [0u8; 1600];
        let mut idle = 0usize;
        while idle < 15_000_000 && out.len() < max_bytes {
            if let Some(len) = e1000::recv_packet(&mut rx) {
                if len >= 54
                    && rx[12] == 0x08
                    && rx[13] == 0x00
                    && rx[23] == 6
                    && rx[26..30] == self.dst_ip
                    && u16::from_be_bytes([rx[34], rx[35]]) == self.dst_port
                    && u16::from_be_bytes([rx[36], rx[37]]) == self.src_port
                {
                    let tcp_hdr_len = ((rx[46] >> 4) as usize) * 4;
                    let flags = rx[47];
                    let ip_total = u16::from_be_bytes([rx[16], rx[17]]) as usize;
                    let payload_start = 34 + tcp_hdr_len;
                    let payload_end = (14 + ip_total).min(len);
                    let pkt_seq = u32::from_be_bytes([rx[38], rx[39], rx[40], rx[41]]);

                    if payload_end > payload_start && pkt_seq == self.ack {
                        let chunk = &rx[payload_start..payload_end];
                        let take = chunk.len().min(max_bytes - out.len());
                        out.extend_from_slice(&chunk[..take]);
                        self.ack = self.ack.wrapping_add(chunk.len() as u32);
                        send_tcp_segment(self.our_mac, self.gw_mac, self.dst_ip, self.src_port, self.dst_port, self.seq, self.ack, 0x10, &[]);
                        idle = 0;
                    }
                    if (flags & 0x01) != 0 {
                        self.ack = self.ack.wrapping_add(1);
                        send_tcp_segment(self.our_mac, self.gw_mac, self.dst_ip, self.dst_port, self.src_port, self.seq, self.ack, 0x11, &[]);
                        break;
                    }
                }
            } else {
                idle += 1;
                core::hint::spin_loop();
            }
        }
        out
    }

    fn pump_rx_once(&mut self) -> bool {
        let mut rx = [0u8; 1600];
        if let Some(len) = e1000::recv_packet(&mut rx) {
            if len >= 54
                && rx[12] == 0x08
                && rx[13] == 0x00
                && rx[23] == 6
                && rx[26..30] == self.dst_ip
                && u16::from_be_bytes([rx[34], rx[35]]) == self.dst_port
                && u16::from_be_bytes([rx[36], rx[37]]) == self.src_port
            {
                let tcp_hdr_len = ((rx[46] >> 4) as usize) * 4;
                let flags = rx[47];
                let ip_total = u16::from_be_bytes([rx[16], rx[17]]) as usize;
                let payload_start = 34 + tcp_hdr_len;
                let payload_end = (14 + ip_total).min(len);
                let pkt_seq = u32::from_be_bytes([rx[38], rx[39], rx[40], rx[41]]);

                if payload_end > payload_start && pkt_seq == self.ack {
                    let chunk = &rx[payload_start..payload_end];
                    self.rx_pending.extend_from_slice(chunk);
                    self.ack = self.ack.wrapping_add(chunk.len() as u32);
                    send_tcp_segment(self.our_mac, self.gw_mac, self.dst_ip, self.src_port, self.dst_port, self.seq, self.ack, 0x10, &[]);
                }
                if (flags & 0x01) != 0 {
                    self.ack = self.ack.wrapping_add(1);
                    send_tcp_segment(self.our_mac, self.gw_mac, self.dst_ip, self.src_port, self.dst_port, self.seq, self.ack, 0x11, &[]);
                    self.eof = true;
                }
                return true;
            }
        }
        false
    }
}

#[derive(Debug)]
pub struct TcpIoError;

impl core::fmt::Display for TcpIoError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("TcpIoError")
    }
}

impl core::error::Error for TcpIoError {}

impl embedded_io::Error for TcpIoError {
    fn kind(&self) -> embedded_io::ErrorKind {
        embedded_io::ErrorKind::Other
    }
}

impl embedded_io::ErrorType for TcpClient {
    type Error = TcpIoError;
}

impl embedded_io::Read for TcpClient {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, Self::Error> {
        if buf.is_empty() {
            return Ok(0);
        }
        let mut idle = 0usize;
        while self.rx_pending.is_empty() && !self.eof && idle < 25_000_000 {
            if self.pump_rx_once() {
                idle = 0;
            } else {
                idle += 1;
                core::hint::spin_loop();
            }
        }
        if self.rx_pending.is_empty() {
            return Ok(0);
        }
        let take = buf.len().min(self.rx_pending.len());
        buf[..take].copy_from_slice(&self.rx_pending[..take]);
        self.rx_pending.drain(..take);
        Ok(take)
    }
}

impl embedded_io::Write for TcpClient {
    fn write(&mut self, buf: &[u8]) -> Result<usize, Self::Error> {
        for chunk in buf.chunks(1400) {
            self.send(chunk);
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
}

/// Faz uma requisição HTTP GET real na internet via DNS + TCP Client.
pub fn http_get(host: &str) -> Result<([u8; 4], Vec<u8>, u64), &'static str> {
    let (ip, _) = resolve_dns(host)?;
    let t0 = tsc::read_tsc();
    let mut client = TcpClient::connect(ip, 80)?;
    let req = format!(
        "GET / HTTP/1.1\r\nHost: {}\r\nUser-Agent: TaoOS/1.0\r\nConnection: close\r\n\r\n",
        host
    );
    client.send(req.as_bytes());
    let body = client.recv_all(2048);
    let us = tsc::cycles_to_us(tsc::read_tsc().saturating_sub(t0));
    Ok((ip, body, us))
}
