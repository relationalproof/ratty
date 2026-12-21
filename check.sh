#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
coverage=false
reference=false
for arg in "$@"; do
    case "$arg" in
        --coverage) coverage=true ;;
        --reference) reference=true ;;
        *) echo "Usage: ./check.sh [--coverage] [--reference]" >&2; exit 2 ;;
    esac
done

bazel=${BAZEL:-../rattle/rattle/build/bazel}
"$bazel" test //experiments/wrap:unit //vt:unit --test_output=all
"$bazel" build //replay:ratty_replay
python3 -B tests/replay.py
if "$reference"; then python3 -B tests/reference.py; fi
if "$coverage"; then tests/coverage.sh; fi
