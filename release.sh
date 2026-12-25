#!/bin/bash
# SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
# SPDX-License-Identifier: MIT

# Publish the version in Cargo.toml as an update. The result, build/repo, goes on any web server that answers plain
# http (contents are protected by a signature, not by the connection).
#   ./release.sh init http://server/path        once: makes the signing key and remembers the address
#   ./release.sh security|patch|feature NOTE…   builds and publishes; each NOTE is one line people get to read
#   ./release.sh renew                          signs the same list again; computers refuse it 60 days after the last time
set -euo pipefail
cd "$(dirname "$0")"
private=${SIGEROS_KEY:-$HOME/.config/sigeros/signing.pem}
usage() { sed -n 's/^#   //p' "$0" >&2; exit 1; }
PATH="$(dirname "$(rustup which cargo --toolchain stable)"):$PATH"
export PATH CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld
mkrepo() { CARGO_PROFILE_RELEASE_STRIP=false CARGO_PROFILE_RELEASE_LTO=off cargo run -q --release -p mkrepo --target-dir target/tools -- "$@"; }

case ${1:-} in
  init)
    case ${2:-} in http://?*) ;; *) echo "the address has to start with http://" >&2; exit 1 ;; esac
    if [ ! -f "$private" ]; then
      mkdir -p "$(dirname "$private")"
      (umask 077; openssl genrsa -out "$private" 4096 2>/dev/null)
      echo "new signing key: $private"
      echo "Keep a copy somewhere safe and never publish it: without it, installed computers accept no further updates."
    fi
    mkdir -p update
    mkrepo key --private "$private" --out update/key.asc
    printf '%s\n' "${2%/}" > update/source
    echo "Commit update/, then build an image: only images made from now on look for updates there." ;;
  security|patch|feature)
    [ $# -ge 2 ] || usage
    [ -f "$private" ] && [ -f update/key.asc ] || { echo "run ./release.sh init first" >&2; exit 1; }
    version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
    kind=$1; shift
    CARGO_TARGET_DIR=target/cross cargo build --release -p os --target aarch64-unknown-linux-musl
    notes=$(mktemp); trap 'rm -f "$notes"' EXIT
    printf '%s\n' "$@" > "$notes"
    mkrepo add --repo build/repo --private "$private" --amros target/cross/aarch64-unknown-linux-musl/release/amros --version "$version" --kind "$kind" --notes "$notes"
    echo "Copy everything in build/repo to $(cat update/source)/"
    echo "Run ./release.sh renew before the list expires." ;;
  renew)
    mkrepo renew --repo build/repo --private "$private"
    echo "Copy build/repo/dists/stable/InRelease to $(cat update/source)/dists/stable/" ;;
  *) usage ;;
esac
