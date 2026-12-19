# TaoOS Metal (`x86_64`)

Sistema operacional bare-metal de **64 bits** escrito do zero em **Rust `no_std`**, com bootloader UEFI próprio, kernel em camadas, sistema de arquivos CoW (`TaoFS`), drivers PCIe/DMA nativos, rede completa com **HTTPS / TLS 1.3**, hipervisor **AMD-V SVM+NPT / Intel VT-x** e multi-tarefa preemptiva em **Ring 3**.

---

## Arquitetura em Camadas

```text
TaoMetal/
├── bootloader/          # Bootloader UEFI próprio (BOOTX64.EFI) — sem GRUB
├── common/              # ABI compartilhada Bootloader <-> Kernel (BootInfo)
├── apps/                # Aplicações independentes em User-Space (Ring 3)
│   ├── hello_app/       # App Rust no_std carregado do TaoFS (336 B)
│   └── httpd_app/       # Servidor HTTP/1.1 JSON isolado em Ring 3 (856 B)
├── docs/                # Documentação técnica completa (Etapas 01–37)
└── kernel/src/
    ├── main.rs          # Bootstrap (_start) e panic_handler
    ├── arch/            # Camada x86_64: GDT/TSS, IDT, Paginação 4 níveis, ACPI, LAPIC/IOAPIC, SMP, TSC, PMU, RDRAND/RTC, SVM/VT-x
    ├── core/            # Núcleo: Memória (Bitmap + Per-CPU 64B), Escalonador Preemptivo, Syscalls/SQPOLL, CoW, HotPatch, CFD, Governor, Watchdog
    ├── drivers/         # Hardware: PCI/PCIe, NVMe, SATA AHCI, Intel e1000, GOP Framebuffer, PS/2, COM1 Serial
    ├── fs/              # Persistência: BlockDevice (NVMe/AHCI), TaoFS (CoW + Dedup + Rollback), MMAP #PF, Typed Zero-Parse
    ├── net/             # Rede: Ethernet, ARP, ICMP, UDP/DNS, TCP Client/Server + TLS 1.3 (embedded-tls)
    └── shell/           # Shell interativo TAO>
```

---

## Principais Recursos

* **Boot & Memória:** Bootloader UEFI próprio (`ExitBootServices`), `BitmapFrameAllocator` O(1) (`trailing_zeros`), `PerCpuAllocator` sem contenção alinhado em 64B, paginação de 4 níveis (`2 MB Huge Pages`, `PAT-WC`, `NXE`, `Guard Page`, mapeamento MMIO dinâmico até 56 TB).
* **SMP & Interrupções:** Trampoline real `16 -> 32 -> 64 bits` (`INIT + SIPI`), `LAPIC + IOAPIC` em modo **Tickless**, NMI Auto-Cura (`watchdog`), `RDRAND` de hardware e CMOS RTC.
* **User-Space (Ring 3):** `syscall`/`sysretq` (`SYS_WRITE`, `SYS_TIME_US`, `SYS_TCP_ACCEPT_HTTP`, `SYS_TCP_REPLY_HTTP`, `SYS_RANDOM`, `SYS_EXIT`), contenção de falhas `#GP`/`#PF` sem derrubar o kernel, carregamento de binários direto do `TaoFS` e **multi-tarefa preemptiva com `CR3` isolado por processo**.
* **Storage & TaoFS:** Drivers nativos **NVMe PCIe** e **SATA AHCI** via DMA, `TaoFS` com Superblock Ping-Pong CoW, deduplicação automática por hash, `fs rollback`, `mmap` sob demanda via `#PF` + `Dirty` bits e persistência tipada **Zero-Parse** (`SCHEMA_HASH`).
* **Rede & Segurança:** Driver **Intel `e1000` (`8086:100E`)** DMA, ARP, ICMP (`ping`), UDP/DNS (`dns`), TCP Client (`curl`) e **HTTPS / TLS 1.3** (`embedded-tls` + `X25519` + `AES-128-GCM-SHA256`).
* **Hipervisor & Inovações Ring 0:** `AMD-V SVM + NPT` (paginação em 2 níveis) / `Intel VT-x`, Live Hot-Patching atômico, Compute-Follows-Data, `TaoRing SQPOLL` e Adaptive Silicon Governor.

---

## Comandos do Shell (`TAO>`)

| Comando | Descrição |
| :--- | :--- |
| `help` | Lista todos os comandos disponíveis |
| `pci` | Escaneia e exibe dispositivos no barramento PCI/PCIe |
| `mem` / `cpu` / `pmu` | Exibe heap, frames 4KB livres, núcleos ACPI/SMP e info CPUID/PMU |
| `rtc` | Lê data/hora UTC do CMOS RTC e testa `RDRAND` |
| `vmx` | Executa MicroVM nativa no hardware (`AMD-V SVM+NPT` / `Intel VT-x`) |
| `disk [nvme\|ahci]` | Lista controladores NVMe/AHCI, seleciona disco ativo e lê LBA 0 via DMA |
| `fs <format\|ls\|put\|get\|rollback>` | Opera o sistema de arquivos CoW `TaoFS` |
| `mmap` | Testa Memory-Mapped Persistence via `#PF` + bits `Dirty` |
| `typed` | Grava e recarrega struct `KernelProfile` sem parser (`SCHEMA_HASH`) |
| `ping` / `dns <host>` | Testa ARP + ICMP Gateway (`10.0.2.2`) e resolução DNS UDP (`10.0.2.3`) |
| `curl <host>` / `https <host>` | Executa `HTTP GET` (TCP:80) e `HTTPS GET` com **TLS 1.3** (TCP:443) |
| `install` / `run <app>` | Grava `hello.bin` / `httpd.bin` no `TaoFS` e executa em Ring 3 |
| `ring3 [fault]` / `mt` | Testa syscall + contenção `#GP` em Ring 3 e multi-tarefa preemptiva `CR3` |
| `clear` / `reboot` | Limpa a tela GOP ou reinicia a máquina |

---

## Como Compilar e Rodar (QEMU + OVMF + KVM)

```bash
cd TaoMetal
./run_qemu.sh
```

O script compila automaticamente o bootloader UEFI (`x86_64-unknown-uefi`), os apps Ring 3 (`hello.bin` e `httpd.bin`), o kernel (`x86_64-unknown-none`), gera a imagem FAT32 `tao_os.img`, cria os discos `tao_nvme.img` e `tao_sata.img`, e inicia o QEMU com aceleração KVM + rede `e1000` (`hostfwd=tcp::8080-:80`).

---

## Documentação Técnica Completa

Veja o índice completo de arquitetura e de todas as 37 etapas em [docs/README.md](docs/README.md) e [docs/arquitetura-do-projeto.md](docs/arquitetura-do-projeto.md).
