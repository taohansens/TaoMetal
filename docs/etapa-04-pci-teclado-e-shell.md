# Etapa 4 — Scanner PCI, Teclado PS/2 (`IRQ1`) e Shell Interativo

**Arquivos principais:**
- `kernel/src/pci.rs` (Varredura do barramento PCI via `0xCF8` / `0xCFC`)
- `kernel/src/keyboard.rs` (PIC 8259 + `IRQ1` porta `0x60` + Ring Buffer)
- `kernel/src/idt.rs` (`irq_stub_1` no vetor `0x21`)
- `kernel/src/main.rs` (Shell `TAO> ` com `sti; hlt`)

---

## 1. Como o SO descobre os dispositivos da placa-mãe (`pci.rs`)
Na arquitetura `x86`, o espaço de configuração PCI fica acessível através de duas portas I/O de 32 bits:
- **`0xCF8` (`CONFIG_ADDRESS`)**: Recebe `(1 << 31) | (bus << 16) | (dev << 11) | (func << 8) | offset`.
- **`0xCFC` (`CONFIG_DATA`)**: Retorna os 32 bits daquele registrador (como `VendorID:DeviceID` no offset `0x00` e `Class:Subclass:ProgIF` no offset `0x08`).

Se `VendorID == 0xFFFF`, não há nada conectado naquele slot. Caso contrário, o TaoOS identifica automaticamente **VGA/GPU**, **Ethernet NIC**, **SATA/AHCI**, **NVMe SSD**, **USB** e **Bridges**.

---

## 2. Interrupções de Teclado PS/2 (`keyboard.rs` + `idt.rs`)
1. Remapeamos o **PIC 8259** para `0x20..0x2F` e desmascaramos apenas o **IRQ1** (máscara `0xFD`).
2. Ao pressionar uma tecla, o controlador `8042` dispara o vetor **`0x21` (`33`)** na IDT.
3. O `irq_stub_1` lê o *scancode* da porta **`0x60`**, envia **EOI (`0x20`)** ao PIC, traduz o *Scancode Set 1* para ASCII e grava em um *ring buffer* lock-free.
4. No loop principal, quando não há teclas no buffer, o TaoOS executa **`hlt`** (com `sti` ativo) — deixando a CPU dormindo em **0% de uso** até o próximo pressionar de tecla!
