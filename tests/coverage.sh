#!/usr/bin/env bash
# Instrument the same Rust-dialect sources used by Rattle. The coverage
# build of the cursor model only removes proof annotations.
set -euo pipefail
cd "$(dirname "$0")/.."
if ! rustc --version >/dev/null 2>&1 && [[ -x "$HOME/.cargo/bin/rustc" ]]; then
    export PATH="$HOME/.cargo/bin:$PATH"
fi
out=build/coverage
mkdir -p "$out"
rm -f "$out"/*.profraw
../osc7501/tests/compat.sh "$PWD/$out/osc7501"
rustc --edition 2024 --crate-name osc7501 --crate-type rlib \
    "$out/osc7501/lib.rs" -o "$out/libosc7501.rlib"
sed -E '/^#!\[targets|^#\[total\]|^    (ensures|requires).*\}$/s/.*//; /^    ensures \{$/,/^    \}$/s/.*//' \
    experiments/wrap/src/lib.rt > "$out/wrap.rs"
rustc --edition 2024 -C instrument-coverage --crate-name wrap --crate-type rlib "$out/wrap.rs" -o "$out/libwrap.rlib"
rustc --edition 2024 --crate-name zip --crate-type rlib tests/zip.rs -o "$out/libzip.rlib"
flags=(--extern "zip=$out/libzip.rlib" --edition 2024 -C instrument-coverage -L "$out" --extern "wrap=$out/libwrap.rlib" --extern "osc7501=$out/libosc7501.rlib")
rustc "${flags[@]}" --crate-name ratty_vt --test vt/src/lib.rs -o "$out/unit"
rustc "${flags[@]}" --crate-name ratty_vt --crate-type rlib vt/src/lib.rs -o "$out/libratty_vt.rlib"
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
