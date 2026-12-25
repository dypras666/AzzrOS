#!/bin/bash
# SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
# SPDX-License-Identifier: MIT

# Build SigerOS. Usage: ./build.sh [vm|sbc] [kernel options]
#        ./build.sh kernel [current|edge]   use the newest Armbian kernel from now on (writes kernel.lock)
set -euo pipefail
cd "$(dirname "$0")"
profile=${1:-vm}
# A Homebrew cargo cannot see the targets rustup installs, so ask rustup for its own.
for t in aarch64-unknown-linux-musl aarch64-unknown-uefi; do
  rustup target list --installed | grep -qx "$t" || rustup target add "$t"
done
PATH="$(dirname "$(rustup which cargo --toolchain stable)"):$PATH"
export PATH CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld

if [ "$profile" = kernel ]; then
  # The same signature check as on the running system.
  CARGO_PROFILE_RELEASE_STRIP=false CARGO_PROFILE_RELEASE_LTO=off cargo run -q --release -p os --target-dir target/tools -- kernel resolve "${2:-current}" > kernel.lock.new
  mv kernel.lock.new kernel.lock
  cat kernel.lock
  exit
fi
# shellcheck source=kernel.lock
. ./kernel.lock
kdir=build/kernel-$release-$package
if [ ! -d "$kdir/boot" ]; then
  mkdir -p build
  deb=$kdir.deb
  [ -f "$deb" ] || { curl -fL --retry 3 -o "$deb.part" "https://apt.armbian.com/$path"; mv "$deb.part" "$deb"; }
  echo "$sha256  $deb" | shasum -a 256 -c -
  rm -rf "$kdir.part"; mkdir -p "$kdir.part"
  # bsdtar reads .deb files directly; elsewhere use ar.
  if tar --version | grep -q bsdtar; then tar -xOf "$deb" data.tar.xz; else ar p "$deb" data.tar.xz; fi | tar -xJf - -C "$kdir.part" ./boot ./lib 2>/dev/null \
    || { echo "could not unpack $deb" >&2; exit 1; }
  mv "$kdir.part" "$kdir"
fi

# Programs that every image has from the start, as packages: the App Store, through which all others come.
programs=()
for f in build/programs/*.deb; do [ -f "$f" ] && programs+=(--program "$f"); done
[ ${#programs[@]} -gt 0 ] || echo "note: build/programs has no packages, so this image has no App Store (see the wiki, Programs)" >&2

CARGO_TARGET_DIR=target/cross cargo build --release -p os --target aarch64-unknown-linux-musl &
a=$!
(cd crates/loader && CARGO_TARGET_DIR=../../target/loader cargo build --release --target aarch64-unknown-uefi) &
b=$!
wait $a; wait $b
# Where updates come from and the key they are signed with, once ./release.sh init has made them.
updates=(); if [ -f update/source ]; then updates=(--update-source update/source --update-key update/key.asc); fi
# The image tool runs here, so it needs none of the size options (and stripping can fail on macOS).
CARGO_PROFILE_RELEASE_STRIP=false CARGO_PROFILE_RELEASE_LTO=off cargo run -q --release -p mkimage --target-dir target/tools -- --kernel "$kdir" --profile "$profile" ${2:+--cmdline "$2"} ${updates[@]+"${updates[@]}"} \
  --amros target/cross/aarch64-unknown-linux-musl/release/amros --loader target/loader/aarch64-unknown-uefi/release/loader.efi \
  ${programs[@]+"${programs[@]}"} --out "build/sigeros-$profile.img"
