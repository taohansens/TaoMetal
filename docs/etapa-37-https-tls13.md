# Etapa 37: HTTPS / TLS 1.3 Real (`embedded-tls` + `RDRAND` + `TcpClient`)

Nesta etapa o **TaoOS** passa a realizar conexões criptografadas **HTTPS (TLS 1.3)** na porta 443 com servidores reais da internet.

## Arquitetura (`tls.rs` + `net.rs` + `entropy.rs`)

1. **Adaptadores Padrão `no_std`**:
   - `net::TcpClient` implementa `embedded_io::Read` e `embedded_io::Write` com bufferização de stream TCP.
   - `entropy::HwRng` implementa `rand_core::RngCore + CryptoRng` usando `RDRAND` direto do silício.
2. **TLS 1.3 (`embedded-tls` v0.19.0)**:
   - Handshake completo **TLS 1.3** (`X25519` ECDHE + `AES-128-GCM-SHA256`) sobre `TcpClient`.
   - Envia `GET / HTTP/1.1` criptografado e lê a resposta HTTP descriptografada.

## Comando no Shell
- `https <host>` (ex: `https google.com` ou `https example.com`).

## Resultado observado (QEMU + KVM + Internet real)
- `[TLS 1.3] CONECTANDO A HTTPS://GOOGLE.COM:443...`
- `[HTTPS TLS 1.3] GOOGLE.COM (172.217.162.174) -> 851B DESCRIPTOGRAFADOS EM 133792 US` (`HTTP/1.1 301 MOVED PERMANENTLY`, `LOCATION: HTTPS://WWW.GOOGLE.COM/`)
