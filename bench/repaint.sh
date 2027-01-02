#!/usr/bin/env bash
# Build the same workload against both optimized portable libraries.
set -euo pipefail
cd "$(dirname "$0")/.."
compile_repaint() {
    local dir=$1 role=$2
    shift 2
    rustc "$@" --edition 2024 -O -L "$dir" --extern "ratty_vt=$dir/libratty_vt.rlib" \
        bench/repaint.rs -o "build/repaint-$role"
}
compile_repaint "${1:?Pass the previous checkout build/abi directory}" previous
compile_repaint build/abi current --cfg retained_layers
python3 -B bench/repaint.py
