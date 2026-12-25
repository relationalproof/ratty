#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
coverage=false
reference=false
strict=false
fuzz=false
frames=false
for arg in "$@"; do
    case "$arg" in
        --coverage) coverage=true ;;
        --reference) reference=true ;;
        --strict) strict=true ;;
        --fuzz) fuzz=true ;;
        --frames) strict=true; frames=true ;;
        *) echo "Usage: ./check.sh [--coverage] [--reference] [--strict] [--fuzz] [--frames]" >&2; exit 2 ;;
    esac
done

bazel=${BAZEL:-../rattle/rattle/build/bazel}
jobs=()
if [[ -n ${BAZEL_JOBS:-} ]]; then jobs=("--jobs=$BAZEL_JOBS"); fi
"$bazel" test "${jobs[@]}" //experiments/wrap:unit //vt:unit --test_output=all
"$bazel" build "${jobs[@]}" //replay:ratty_replay
python3 -B tests/replay.py
if "$reference" || "$strict" || "$fuzz"; then ./bench/build.sh; fi
if "$reference"; then python3 -B tests/reference.py; fi
if "$coverage"; then tests/coverage.sh; fi
if "$strict"; then
    ./abi/check.sh
    rustc --edition 2024 -O -L build/abi --extern ratty_vt=build/abi/libratty_vt.rlib \
        bench/allocations.rs -o build/abi/allocations
    build/abi/allocations
    python3 -B bench/test_bench.py
    python3 -B bench/test_migration.py
    python3 -B bench/test_substitution.py
    python3 -B bench/test_annotations.py
    python3 -B bench/test_oracles.py
    RATTY_GRAPHICS_REPORT=build/graphics.json python3 -B bench/test_graphics.py
    cmp bench/graphics.json build/graphics.json
    python3 -B bench/test_sixel.py
    cmp bench/sixel.json build/sixel.json
    python3 -B bench/graphics_bench.py
    python3 -B bench/graphics_regression.py build/graphics-bench.json
    python3 -B bench/inventory.py
    python3 -B bench/behavior.py
    python3 -B bench/input_check.py --json build/input.json
    python3 -B bench/cross_input.py
    python3 -B bench/abi_input.py
    python3 -B bench/test_pty.py
    python3 -B bench/test_tui.py
    python3 -B bench/verify.py --strict --editor --json build/verify.json
fi
if "$frames"; then python3 -B bench/test_latency.py; fi
if "$fuzz"; then
    python3 -B tests/checkpoints.py
    if "$strict"; then
        python3 -B tests/abi_checkpoints.py
        python3 -B tests/abi_checkpoints.py --round-trip-only
    fi
    python3 -B bench/fuzz.py --seed 7501 --cases 4096
    python3 -B bench/fuzz.py --seed 20261221 --cases 4096
    python3 -B bench/fuzz.py --interactive --seed 7501 --cases 1024
    python3 -B bench/test_fuzz.py
fi
