#!/bin/bash
set -e

echo "[CI 1/4] Localizando OVMF..."
OVMF_CODE=""
for path in /usr/share/OVMF/OVMF_CODE.fd /usr/share/OVMF/OVMF_CODE_4M.fd /usr/share/ovmf/OVMF.fd /usr/share/qemu/OVMF.fd; do
    if [ -f "$path" ]; then
        OVMF_CODE="$path"
        break
    fi
done
if [ -z "$OVMF_CODE" ]; then
    echo "ERRO: OVMF nao encontrado."
    exit 1
fi
echo "Usando OVMF: $OVMF_CODE"

echo "[CI 2/4] Compilando Bootloader, Apps e Kernel (0 warnings check + ci-autotest)..."
(cd bootloader && cargo build --release)
(cd apps/hello_app && cargo build --release && objcopy -O binary target/x86_64-unknown-none/release/hello_app hello.bin)
(cd apps/httpd_app && cargo build --release && objcopy -O binary target/x86_64-unknown-none/release/httpd_app httpd.bin)
(cd kernel && cargo build --release --features ci-autotest)

echo "[CI 3/4] Montando imagens temporarias de teste..."
dd if=/dev/zero of=/tmp/tao_ci.img bs=1M count=64 status=none
mformat -i /tmp/tao_ci.img -F ::
mmd -i /tmp/tao_ci.img ::/EFI ::/EFI/BOOT
mcopy -i /tmp/tao_ci.img bootloader/target/x86_64-unknown-uefi/release/tao_bootloader.efi ::/EFI/BOOT/BOOTX64.EFI
mcopy -i /tmp/tao_ci.img kernel/target/x86_64-unknown-none/release/tao_kernel ::/kernel.elf
dd if=/dev/zero of=/tmp/tao_ci_nvme.img bs=1M count=16 status=none

KVM_ARGS=""
if [ -r /dev/kvm ] && [ -w /dev/kvm ]; then
    KVM_ARGS="-enable-kvm -cpu host"
fi

echo "[CI 4/4] Executando QEMU Headless (Bateria de 10 Testes Bare-Metal)..."
set +e
timeout 30 qemu-system-x86_64 \
    $KVM_ARGS \
    -display none \
    -device isa-debug-exit,iobase=0xf4,iosize=0x04 \
    -drive if=pflash,format=raw,readonly=on,file="$OVMF_CODE" \
    -drive format=raw,file=/tmp/tao_ci.img \
    -drive file=/tmp/tao_ci_nvme.img,if=none,id=nvm,format=raw \
    -device nvme,serial=TAOCITEST,drive=nvm \
    -netdev user,id=net0 \
    -device e1000,netdev=net0 \
    -smp 4 \
    -m 256M \
    -serial stdio
RC=$?
set -e

rm -f /tmp/tao_ci.img /tmp/tao_ci_nvme.img

if [ "$RC" -eq 33 ]; then
    echo "========================================================"
    echo "[CI PASS] TODOS OS TESTES BARE-METAL PASSARAM! (exit=33)"
    echo "========================================================"
    exit 0
else
    echo "========================================================"
    echo "[CI FAIL] Bateria falhou ou timeout (exit=$RC)"
    echo "========================================================"
    exit 1
fi
