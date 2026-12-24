#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
if ! rustc --version >/dev/null 2>&1 && [[ -x "$HOME/.cargo/bin/rustc" ]]; then
    export PATH="$HOME/.cargo/bin:$PATH"
fi
jobs=()
if [[ -n ${BAZEL_JOBS:-} ]]; then jobs=("--jobs=$BAZEL_JOBS"); fi
"${BAZEL:-../rattle/rattle/build/bazel}" build "${jobs[@]}" //bench:ratty_probe
./tools/compat.sh
dir=build/public
cc -std=c11 -O3 -Wall -Wextra -Werror -I"$dir/install/include" \
    -c bench/ghost/adapter.c -o "$dir/adapter.o"
rustc --edition=2024 -O bench/ghost/src/main.rs -C link-arg="$dir/adapter.o" \
    -C link-arg="$dir/install/lib/libghostty-vt.a" -l png -o "$dir/ghost_probe"
cc -std=c11 -Wall -Wextra -Werror -I"$dir/install/include" bench/ghost/log.c \
    "$dir/install/lib/libghostty-vt.a" -o "$dir/ghost_log"
