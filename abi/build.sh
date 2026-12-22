#!/usr/bin/env bash
# Produce a versioned Linux shared library from the same terminal sources.
set -euo pipefail
cd "$(dirname "$0")/.."
out=build/abi
mkdir -p "$out"
profile=(-O)
source tools/shared.sh
rustc "${flags[@]}" --extern "ratty_vt=$out/libratty_vt.rlib" --crate-name ratty \
    --crate-type cdylib -C link-arg=-Wl,-soname,libratty.so.1 abi/lib.rs -o "$out/libratty.so.1"
ln -sf libratty.so.1 "$out/libratty.so"
cp abi/ratty.h "$out/"
