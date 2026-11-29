#!/bin/sh
# Build enumerate-os and run it in QEMU with OVMF, serial on stdio.
#
#   ./run-qemu.sh            build + run interactively (serial console here)
#   ./run-qemu.sh capture    build + run headless, write serial log to
#                            serial.log and power off on `exit`
#
# OVMF firmware: set OVMF_CODE / OVMF_VARS to override the search below.
set -e
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"

cargo build --release --target x86_64-unknown-uefi

ESP=target/esp
rm -rf "$ESP"
mkdir -p "$ESP/EFI/BOOT"
cp target/x86_64-unknown-uefi/release/enumerate-os.efi "$ESP/EFI/BOOT/BOOTX64.EFI"

OVMF_CODE=${OVMF_CODE:-}
OVMF_VARS=${OVMF_VARS:-}
for d in /usr/share/OVMF /usr/share/qemu /usr/share/edk2/x64; do
    [ -z "$OVMF_CODE" ] && [ -f "$d/OVMF_CODE.fd" ] && OVMF_CODE="$d/OVMF_CODE.fd"
    [ -z "$OVMF_CODE" ] && [ -f "$d/OVMF_CODE_4M.fd" ] && OVMF_CODE="$d/OVMF_CODE_4M.fd"
    [ -z "$OVMF_VARS" ] && [ -f "$d/OVMF_VARS.fd" ] && OVMF_VARS="$d/OVMF_VARS.fd"
    [ -z "$OVMF_VARS" ] && [ -f "$d/OVMF_VARS_4M.fd" ] && OVMF_VARS="$d/OVMF_VARS_4M.fd"
done
if [ -z "$OVMF_CODE" ] || [ -z "$OVMF_VARS" ]; then
    echo "OVMF firmware not found (install the 'ovmf' package or set OVMF_CODE/OVMF_VARS)" >&2
    exit 1
fi
cp "$OVMF_VARS" target/OVMF_VARS.fd

if [ "$1" = "capture" ]; then
    # Feed the shell commands over serial: enumerate again, list the
    # Component Name 2 human-readable names, then exit.
    # The delay matters: bytes sent while OVMF is still booting are read
    # (and dropped) by the firmware's own serial console.
    (sleep 20; printf 'all\nnames\nexit\n'; sleep 10) | timeout 120 qemu-system-x86_64 \
        -machine q35 -m 256 -cpu max \
        -drive if=pflash,format=raw,readonly=on,file="$OVMF_CODE" \
        -drive if=pflash,format=raw,file=target/OVMF_VARS.fd \
        -drive format=raw,file=fat:rw:"$ESP" \
        -serial stdio -display none -no-reboot \
        | tee serial.log
else
    exec qemu-system-x86_64 \
        -machine q35 -m 256 -cpu max \
        -drive if=pflash,format=raw,readonly=on,file="$OVMF_CODE" \
        -drive if=pflash,format=raw,file=target/OVMF_VARS.fd \
        -drive format=raw,file=fat:rw:"$ESP" \
        -serial stdio -display none -no-reboot
fi
