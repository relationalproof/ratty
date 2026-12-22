#!/usr/bin/env bash
# Instrument the same Rust-dialect sources used by Rattle. The coverage
# build of the cursor model only removes proof annotations.
set -euo pipefail
cd "$(dirname "$0")/.."
out=build/coverage
mkdir -p "$out"
rm -f "$out"/*.profraw
profile=(-C instrument-coverage)
source tools/shared.sh
rustc "${flags[@]}" --crate-name ratty_vt --test vt/src/lib.rs -o "$out/unit"
rustc "${flags[@]}" --extern "ratty_vt=$out/libratty_vt.rlib" replay/src/main.rs -o "$out/replay"
export LLVM_PROFILE_FILE="$out/%m.profraw"
"$out/unit"
RATTY_REPLAY="$out/replay" python3 -B tests/replay.py
"${LLVM_PROFDATA:-llvm-profdata}" merge -sparse "$out"/*.profraw -o "$out/all.profdata"
opts=("$out/unit" -object "$out/replay" -instr-profile="$out/all.profdata" -ignore-filename-regex='(tests.rs|/rustc/|/rustlib/)')
cov=${LLVM_COV:-llvm-cov}
"$cov" report "${opts[@]}" | tee "$out/report.txt"
"$cov" show "${opts[@]}" > "$out/lines.txt"
# Read LLVM's region, function, and line columns. Reject empty reports.
awk '/^TOTAL / { found = 1; if ($4 + 0 < 97 || $7 + 0 < 100 || $10 + 0 < 99) exit 1 }
     END { if (!found) exit 1 }' "$out/report.txt"
