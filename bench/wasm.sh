#!/usr/bin/env bash
# Run after bench/build.sh has verified and unpacked the public reference.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD/build/public
source_dir=libghostty-vt-1.0.0
(
    cd "$root/$source_dir"
    export GIT_CEILING_DIRECTORIES="$root" ZIG_GLOBAL_CACHE_DIR="$root/global"
    "$root/zig-x86_64-linux-0.17.1/zig" build -Doptimize=ReleaseFast -Dsimd=false \
        -Dtarget=wasm32-freestanding -Dcpu=baseline --system "$root/$source_dir-deps" \
        --prefix "$root/wasm" --cache-dir "$root/cache"
)
./wasm/build.sh
node bench/ghost/wasm.mjs
