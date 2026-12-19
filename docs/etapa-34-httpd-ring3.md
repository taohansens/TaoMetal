# Etapa 34: Servidor HTTP Isolado em Ring 3 (`httpd.bin`) via Syscalls de Rede (Fase 3)

Nesta etapa movemos a aplicação HTTP completamente para **Ring 3** ([apps/httpd_app](file:///e:/TEMP/TaoOs/TaoMetal/apps/httpd_app/src/main.rs)), mantendo no Kernel (Ring 0) apenas as primitivas de transporte TCP/IP ([net.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/net.rs)).

## Arquitetura

1. **Kernel (Ring 0)**:
   - `net::tcp_accept_payload` + `net::tcp_reply_and_close`: cuidam de Ethernet, ARP, ICMP, handshake TCP e entrega do payload para User-Space.
   - Syscalls em [uring.rs](file:///e:/TEMP/TaoOs/TaoMetal/kernel/src/uring.rs): `SYS_TCP_ACCEPT_HTTP (10)` e `SYS_TCP_REPLY_HTTP (11)`, ambas validando ponteiros do usuário (`is_valid_user_range`).
2. **Serviço HTTP em Ring 3 (`httpd.bin` — 856 bytes)**:
   - Compilado em Rust `no_std` sem `alloc` e gravado no **TaoFS** via `install`.
   - Executado com `run httpd.bin`: responde `HTTP/1.1 200 OK` JSON (`{"service":"httpd.bin","ring":3,"isolated":true,"requests":N}`) direto em `http://localhost:8080`.

## Resultado observado (QEMU + KVM + Browser no Windows)
- `[EXEC] CARREGANDO 'HTTPD.BIN' DO TAOFS (LBA=200, 856B) -> RING 3...`
- `[EXEC] 'HTTPD.BIN' ENCERROU COM EXIT_CODE=12` (12 requisições HTTP servidas fora do kernel, encerrado limpo ao pressionar uma tecla).
