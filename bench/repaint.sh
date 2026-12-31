#!/usr/bin/env bash
# Build the same workload against both optimized portable libraries.
set -euo pipefail
cd "$(dirname "$0")/.."
compile_repaint() {
    rustc --edition 2024 -O -L "$1" --extern "ratty_vt=$1/libratty_vt.rlib" \
        bench/repaint.rs -o "build/repaint-$2"
}
compile_repaint "${1:?Pass the previous checkout build/abi directory}" previous
compile_repaint build/abi current
python3 -B bench/repaint.py
