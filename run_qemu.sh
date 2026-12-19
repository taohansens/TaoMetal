#!/bin/bash
set -e

echo "[1/4] Verificando toolchains Rust e dependencias..."
rustup target add x86_64-unknown-uefi x86_64-unknown-none >/dev/null 2>&1 || true

for cmd in qemu-system-x86_64 mformat mmd mcopy; do
    if ! command -v $cmd >/dev/null 2>&1; then
        echo "Dependencia '$cmd' nao encontrada. Instalando qemu-system-x86, ovmf e mtools..."
        sudo apt update && sudo apt install -y qemu-system-x86 ovmf mtools
        break
    fi
done

OVMF_CODE=""
for path in /usr/share/OVMF/OVMF_CODE.fd /usr/share/OVMF/OVMF_CODE_4M.fd /usr/share/ovmf/OVMF.fd /usr/share/qemu/OVMF.fd; do
    if [ -f "$path" ]; then
        OVMF_CODE="$path"
        break
    fi
done

if [ -z "$OVMF_CODE" ]; then
    OVMF_CODE=$(find /usr/share -iname "*OVMF_CODE*.fd" -o -iname "OVMF.fd" 2>/dev/null | head -n 1 || true)
fi

if [ -z "$OVMF_CODE" ]; then
    echo "OVMF nao encontrado! Instalando pacote ovmf..."
    sudo apt update && sudo apt install -y ovmf
    OVMF_CODE=$(find /usr/share -iname "*OVMF_CODE*.fd" -o -iname "OVMF.fd" 2>/dev/null | head -n 1 || true)
fi

if [ -z "$OVMF_CODE" ]; then
    echo "ERRO: Nao foi possivel localizar o firmware OVMF em /usr/share."
    exit 1
fi
echo "Usando firmware UEFI: $OVMF_CODE"

echo "[2/4] Compilando Bootloader UEFI (tao_bootloader.efi)..."
(cd bootloader && cargo build --release)

echo "[2.5/4] Compilando Apps User-Space Ring 3 (hello.bin, httpd.bin)..."
(cd apps/hello_app && cargo build --release && objcopy -O binary target/x86_64-unknown-none/release/hello_app hello.bin)
(cd apps/httpd_app && cargo build --release && objcopy -O binary target/x86_64-unknown-none/release/httpd_app httpd.bin)

echo "[3/4] Compilando Kernel Bare-Metal (kernel.elf)..."
(cd kernel && cargo build --release)

echo "[4/4] Gerando imagem FAT32 bootavel (tao_os.img - 64 MB)..."
dd if=/dev/zero of=tao_os.img bs=1M count=64 status=none
mformat -i tao_os.img -F ::
mmd -i tao_os.img ::/EFI ::/EFI/BOOT
mcopy -i tao_os.img bootloader/target/x86_64-unknown-uefi/release/tao_bootloader.efi ::/EFI/BOOT/BOOTX64.EFI
mcopy -i tao_os.img kernel/target/x86_64-unknown-none/release/tao_kernel ::/kernel.elf

if [ ! -f tao_nvme.img ]; then
    echo "Criando disco NVMe de 16 MB (tao_nvme.img)..."
    dd if=/dev/zero of=tao_nvme.img bs=1M count=16 status=none
fi

if [ ! -f tao_sata.img ]; then
    echo "Criando disco SATA AHCI de 16 MB (tao_sata.img)..."
    dd if=/dev/zero of=tao_sata.img bs=1M count=16 status=none
fi

echo "========================================================"
echo "Imagem bootavel pronta: tao_os.img"
echo "Iniciando QEMU + OVMF (Pressione Ctrl+A depois X para sair)"
echo "========================================================"

KVM_ARGS=""
if [ -r /dev/kvm ] && [ -w /dev/kvm ]; then
    echo "KVM detectado! Habilitando aceleracao por hardware (-enable-kvm -cpu host)..."
    KVM_ARGS="-enable-kvm -cpu host"
else
    echo "Aviso: /dev/kvm indisponivel; rodando QEMU em modo emulado."
fi

qemu-system-x86_64 \
    $KVM_ARGS \
    -drive if=pflash,format=raw,readonly=on,file="$OVMF_CODE" \
    -drive format=raw,file=tao_os.img \
    -drive file=tao_nvme.img,if=none,id=nvm,format=raw \
    -device nvme,serial=TAONVME01,drive=nvm \
    -device ahci,id=ahci \
    -drive id=sata0,file=tao_sata.img,if=none,format=raw \
    -device ide-hd,drive=sata0,bus=ahci.0 \
    -netdev user,id=net0,hostfwd=tcp::8080-:80 \
    -device e1000,netdev=net0 \
    -smp 4 \
    -m 256M \
    -serial stdio
