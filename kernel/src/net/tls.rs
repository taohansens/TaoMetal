#![allow(dead_code)]

use crate::arch::entropy; 
use crate::net::stack as net; 
use crate::arch::tsc; 
use alloc::format;
use alloc::vec;
use alloc::vec::Vec;
use embedded_io::Write;
use embedded_tls::blocking::{
    Aes128GcmSha256, TlsConfig, TlsConnection, TlsContext, UnsecureProvider,
};

/// Realiza uma requisição HTTPS (TLS 1.3 real na porta 443) usando `embedded-tls` + `TcpClient` + `RDRAND`.
pub fn https_get(host: &str) -> Result<([u8; 4], Vec<u8>, u64), &'static str> {
    let (ip, _) = net::resolve_dns(host)?;
    let t0 = tsc::read_tsc();
    let tcp = net::TcpClient::connect(ip, 443)?;

    let mut read_buf = vec![0u8; 16640];
    let mut write_buf = vec![0u8; 16640];

    let config = TlsConfig::new().with_server_name(host);
    let mut tls: TlsConnection<'_, net::TcpClient, Aes128GcmSha256> =
        TlsConnection::new(tcp, &mut read_buf, &mut write_buf);

    let provider = UnsecureProvider::new::<Aes128GcmSha256>(entropy::HwRng);
    tls.open(TlsContext::new(&config, provider))
        .map_err(|_| "Falha no handshake TLS 1.3")?;

    let req = format!(
        "GET / HTTP/1.1\r\nHost: {}\r\nUser-Agent: TaoOS-TLS13/1.0\r\nConnection: close\r\n\r\n",
        host
    );
    tls.write_all(req.as_bytes())
        .map_err(|_| "Erro enviando HTTP sobre TLS")?;
    tls.flush().map_err(|_| "Erro flush TLS")?;

    let mut resp = Vec::new();
    let mut tmp = [0u8; 1024];
    for _ in 0..8 {
        match tls.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                let take = n.min(2048 - resp.len());
                resp.extend_from_slice(&tmp[..take]);
                if resp.len() >= 2048 {
                    break;
                }
            }
            Err(_) => break,
        }
    }

    let us = tsc::cycles_to_us(tsc::read_tsc().saturating_sub(t0));
    Ok((ip, resp, us))
}
