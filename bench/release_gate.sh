#!/usr/bin/env bash
# Both checkouts must have run abi/build.sh with the same Rust toolchain.
set -euo pipefail
cd "$(dirname "$0")/.."
compile_probe() {
    rustc --edition 2024 -O -L "$1" --extern "ratty_vt=$1/libratty_vt.rlib" \
        bench/release_probe.rs -o "build/release-$2"
}
compile_probe "${1:?Pass the previous checkout build/abi directory}" previous
compile_probe build/abi current
python3 -B bench/release_gate.py
