#!/usr/bin/env bash
# Produce a versioned shared library from the same terminal sources.
set -euo pipefail
cd "$(dirname "$0")/.."
source abi/platform.sh
out=$abi_dir
mkdir -p "$out"
if [[ ${RATTY_ABI_BACKEND:-rustc} == rattle ]]; then
    "${BAZEL:-../rattle/rattle/build/bazel}" build --jobs="${BAZEL_JOBS:-4}" //abi:libratty.so.1
    install -m 755 "bazel-bin/abi/$library" "$out/$library"
    readelf -d "$out/$library" | grep -q 'FLAGS_1.*NODELETE'
else
    profile=(-O)
    source tools/shared.sh
    rustc "${flags[@]}" --extern "ratty_vt=$out/libratty_vt.rlib" --crate-name ratty \
        --crate-type cdylib -C link-arg="$identity" abi/lib.rs -o "$out/$library"
fi
ln -sf "$library" "$out/$link"
cp abi/ratty.h "$out/"
