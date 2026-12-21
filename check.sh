#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
bazel=${BAZEL:-../rattle/rattle/build/bazel}
"$bazel" test //experiments/wrap:unit //vt:unit --test_output=all
"$bazel" build //replay:ratty_replay
python3 -B tests/replay.py
