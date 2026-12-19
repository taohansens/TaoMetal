# Etapa 36: Preparação para TLS 1.3 (`RDRAND` + `CMOS RTC` + `TCP Client`)

Nesta etapa preparamos toda a infraestrutura de kernel necessária para conexões **HTTPS / TLS 1.3**:

1. **Entropia Criptográfica de Hardware ([entropy.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/entropy.rs))**:
   - Verifica `CPUID.01H:ECX[30]` e lê 64 bits de aleatoriedade direto da instrução **`RDRAND`** do silício (exposta também em Ring 3 via `SYS_RANDOM (12)` em [uring.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/uring.rs)).
2. **Relógio Real CMOS RTC (`0x70`/`0x71`)**:
   - Lê data e hora atuais (`year/month/day/hour/minute/second` UTC), essencial para validar expiração de certificados X.509 no TLS.
3. **TCP Client Ativo ([net.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/net.rs))**:
   - `TcpClient::connect(ip, port)` faz o handshake `SYN -> SYN+ACK -> ACK`, `send()` e `recv_all()` com `ACK`/`FIN` completos.
   - `net::http_get(host)` resolve DNS + conecta na porta 80 + faz `HTTP/1.1 GET /` real na internet (`curl <host>`).

## Comandos no Shell
- `rtc`: exibe data/hora do CMOS RTC e testa `RDRAND` de hardware.
- `curl <host>`: executa `DNS + TCP + HTTP GET` real na internet (ex: `curl example.com`).

## Resultado observado (QEMU + KVM + Internet real)
- `RTC`: `DATA=2026-12-19 16:56:49 UTC | RDRAND=HW (0XE2A0FB031E011121)`
- `CURL GOOGLE.COM`: `(172.217.29.238) -> 792B EM 63756 US` (`HTTP/1.1 301 MOVED PERMANENTLY`, `DATE: SAT, 19 DEC 2026 16:56:57 GMT`)
