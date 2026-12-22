#!/usr/bin/env bash
# Produce a versioned shared library from the same terminal sources.
set -euo pipefail
cd "$(dirname "$0")/.."
source abi/platform.sh
out=build/abi
mkdir -p "$out"
profile=(-O)
source tools/shared.sh
rustc "${flags[@]}" --extern "ratty_vt=$out/libratty_vt.rlib" --crate-name ratty \
    --crate-type cdylib -C link-arg="$identity" abi/lib.rs -o "$out/$library"
ln -sf "$library" "$out/$link"
cp abi/ratty.h "$out/"
