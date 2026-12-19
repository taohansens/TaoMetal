# Arquitetura e Organização do Projeto (`TaoMetal`)

O projeto agora é dividido em camadas claras, separando **Firmware/Boot**, **Arquitetura de CPU**, **Núcleo do Kernel**, **Drivers de Hardware**, **Sistema de Arquivos**, **Rede**, **Shell** e **Aplicações em Ring 3**:

```text
TaoMetal/
├── bootloader/          # Bootloader UEFI próprio (BOOTX64.EFI)
├── common/              # Structs compartilhadas Bootloader <-> Kernel (BootInfo)
├── apps/                # Aplicações independentes em User-Space (Ring 3)
│   ├── hello_app/       # App Rust no_std (336B)
│   └── httpd_app/       # Servidor HTTP Rust no_std (856B)
└── kernel/src/
    ├── main.rs          # Bootstrap (_start) e Panic Handler
    ├── arch/            # Código específico de CPU x86_64 (GDT, IDT, Paginação, ACPI, APIC, SMP, TSC, PMU, RDRAND/RTC, SVM/VT-x)
    ├── core/            # Núcleo independente de hardware (Memória, Escalonador Preemptivo, Syscalls/SQPOLL, CoW, HotPatch, CFD, Governor, Watchdog)
    ├── drivers/         # Drivers de dispositivos (PCIe, NVMe, AHCI, Intel e1000, GOP Framebuffer, PS/2, COM1 Serial)
    ├── fs/              # Persistência (BlockDevice, TaoFS CoW/Dedup, MMAP #PF, Typed Zero-Parse)
    ├── net/             # Pilha de Rede (Ethernet/ARP/ICMP/UDP/DNS/TCP + TLS 1.3 HTTPS)
    └── shell/           # Interface interativa TAO> separada do kernel init
```
