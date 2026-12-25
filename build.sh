#!/bin/bash
# Build amrbianos. Usage: ./build.sh [vm|sbc] [kernel options]
set -euo pipefail
cd "$(dirname "$0")"
profile=${1:-vm}
kver=26.11.10
kfile=pool/main/l/linux-6.18.70/linux-image-current-arm64_26.11.10_arm64__6.18.70-Sfaea-D5c86-P8b6e-Cac53-Hf411-HKff8b-Vc222-B4b46-CVEa1da-R448a.deb
ksum=4181173f70f8602cf2f735446786dd981da0e0bd7093061ac097054a6b921f94

# A Homebrew cargo cannot see the targets rustup installs, so ask rustup for its own.
for t in aarch64-unknown-linux-musl aarch64-unknown-uefi; do
  rustup target list --installed | grep -qx "$t" || rustup target add "$t"
done
PATH="$(dirname "$(rustup which cargo --toolchain stable)"):$PATH"
export PATH CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld

kdir=build/kernel-$kver
if [ ! -d "$kdir/boot" ]; then
  mkdir -p build
  deb=build/kernel-$kver.deb
  [ -f "$deb" ] || { curl -fL --retry 3 -o "$deb.part" "https://apt.armbian.com/$kfile"; mv "$deb.part" "$deb"; }
  echo "$ksum  $deb" | shasum -a 256 -c -
  rm -rf "$kdir.part"; mkdir -p "$kdir.part"
  # bsdtar reads .deb files directly; elsewhere use ar.
  if tar --version | grep -q bsdtar; then tar -xOf "$deb" data.tar.xz; else ar p "$deb" data.tar.xz; fi | tar -xJf - -C "$kdir.part" ./boot ./lib 2>/dev/null \
    || { echo "could not unpack $deb" >&2; exit 1; }
  mv "$kdir.part" "$kdir"
fi

CARGO_TARGET_DIR=target/cross cargo build --release -p os --target aarch64-unknown-linux-musl &
a=$!
(cd crates/loader && CARGO_TARGET_DIR=../../target/loader cargo build --release --target aarch64-unknown-uefi) &
b=$!
wait $a; wait $b
# The image tool runs here, so it needs none of the size options (and stripping can fail on macOS).
CARGO_PROFILE_RELEASE_STRIP=false CARGO_PROFILE_RELEASE_LTO=off cargo run -q --release -p mkimage --target-dir target/tools -- --kernel "$kdir" --profile "$profile" ${2:+--cmdline "$2"} \
  --amros target/cross/aarch64-unknown-linux-musl/release/amros --loader target/loader/aarch64-unknown-uefi/release/loader.efi \
  --out "build/amrbianos-$profile.img"
