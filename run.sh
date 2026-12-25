#!/bin/bash
# SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
# SPDX-License-Identifier: MIT

# Start the image in QEMU, on a copy that keeps its files between runs. Usage: ./run.sh [--reset]
#        ./run.sh --install FILE.deb...   add programs; they are installed when it starts
set -euo pipefail
cd "$(dirname "$0")"
img=build/sigeros-vm.img disk=build/vm-disk.img
[ -f "$img" ] || ./build.sh vm
if [ "${1:-}" = --install ]; then
  shift
  [ -f "$disk" ] || { echo "start it once first, with ./run.sh" >&2; exit 1; }
  if pgrep -f "qemu-system-aarch64 -name (sigeros|sigeros) " >/dev/null; then echo "it is running; shut it down first, or open the .deb file inside it" >&2; exit 1; fi
  CARGO_PROFILE_RELEASE_STRIP=false CARGO_PROFILE_RELEASE_LTO=off cargo run -q --release -p mkimage --target-dir target/tools -- --put "$disk" "$@"
  set --
fi
if [ "${1:-}" = --reset ] || [ ! -f "$disk" ]; then cp "$img" "$disk"; truncate -s 2G "$disk"
elif part() { dd if="$1" bs=1048576 skip=1 count=18 2>/dev/null; }; ! cmp -s <(part "$img") <(part "$disk"); then
  # A newer build: replace the system partition (1 to 19 MiB) and leave the files on the other one alone.
  if pgrep -f "qemu-system-aarch64 -name (sigeros|sigeros) " >/dev/null; then echo "SigerOS is already running; shut it down first" >&2; exit 1; fi
  if [ "$(dd if="$img" bs=1 skip=1056 count=16 2>/dev/null | xxd -p)" = "$(dd if="$disk" bs=1 skip=1056 count=16 2>/dev/null | xxd -p)" ]; then
    dd if="$img" of="$disk" bs=1048576 skip=1 seek=1 count=18 conv=notrunc 2>/dev/null
    echo "system updated; your files are unchanged"
  else
    echo "this build has a different disk layout, so the old system is started; ./run.sh --reset installs the new one and erases your files" >&2
  fi
fi
fw=$(for d in /opt/homebrew/share/qemu /usr/local/share/qemu /usr/share/qemu /usr/share/AAVMF; do ls "$d"/edk2-aarch64-code.fd "$d"/AAVMF_CODE.fd 2>/dev/null; done | head -1 || true)
[ -n "$fw" ] || { echo "UEFI firmware for QEMU not found" >&2; exit 1; }
accel=tcg cpu=max
if [ "$(uname -sm)" = "Darwin arm64" ]; then accel=hvf cpu=host; elif [ -w /dev/kvm ] && [ "$(uname -m)" = aarch64 ]; then accel=kvm cpu=host; fi
# While the network settings share something, this computer can reach it: smb://127.0.0.1:4450/Publik and vnc://127.0.0.1:5901.
net=user,model=virtio-net-pci
for p in 4450-:445 5901-:5900; do
  if ! (exec 3<>"/dev/tcp/127.0.0.1/${p%%-*}") 2>/dev/null; then net+=",hostfwd=tcp:127.0.0.1:$p"; fi
done
display=()
# Lets the window be resized; the desktop then takes on its size.
[ "$(uname -s)" = Darwin ] && display=(-display cocoa,zoom-to-fit=on)
exec qemu-system-aarch64 -name sigeros -M virt -accel $accel -cpu $cpu -smp 4 -m 1G -bios "$fw" \
  -drive file="$disk",format=raw,if=virtio -nic $net \
  -device virtio-gpu-pci,xres=1280,yres=800 -device qemu-xhci -device usb-kbd -device usb-tablet ${display[@]+"${display[@]}"}
