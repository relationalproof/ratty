#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
out=build/wasm
mkdir -p "$out"
wasm=true
profile=(-O)
source tools/shared.sh
rustc "${flags[@]}" --extern "ratty_vt=$out/libratty_vt.rlib" --crate-name ratty \
    --crate-type cdylib -C strip=symbols abi/lib.rs -o "$out/ratty.wasm"
