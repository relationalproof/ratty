#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
if ! cargo --version >/dev/null 2>&1 && [[ -x "$HOME/.cargo/bin/cargo" ]]; then
    export PATH="$HOME/.cargo/bin:$PATH"
fi
"${BAZEL:-../rattle/rattle/build/bazel}" build //bench:ratty_probe
cargo build --locked --release --manifest-path bench/ghost/Cargo.toml
