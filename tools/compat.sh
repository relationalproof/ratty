#!/usr/bin/env bash
# Build the reference from the official source and offline dependency bundle.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $(uname -sm) == "Linux x86_64" ]] || { echo "Expected x86-64 Linux" >&2; exit 1; }
mkdir -p build/public
cd build/public
root=$PWD

unpack() {
    local url=$1 digest=$2 directory=$3 archive=${1##*/}
    if [[ ! -f $archive ]]; then
        curl -fsSL --retry 3 -o "$archive.part" "$url"
        mv "$archive.part" "$archive"
    fi
    echo "$digest  $archive" | sha256sum -c -
    if [[ ! -f .$digest ]]; then
        tar -xf "$archive"
        test -d "$directory"
        touch ".$digest"
    fi
}

source_dir=libghostty-vt-1.0.0
base=https://release.files.ghostty.org/libghostty-vt/1.0.0
unpack "$base/$source_dir.tar.gz" \
    4a6ef758be721923e1969e7b81b443dcc92d8dd3fb5a39600c03a8817a753676 "$source_dir"
unpack "$base/$source_dir-deps.tar.gz" \
    4d5ea5e448e4c7ea8fb55ccbaa8668f2a97d44f438cee831e2b7ecd162d85c29 "$source_dir-deps"
unpack https://ziglang.org/download/0.17.1/zig-x86_64-linux-0.17.1.tar.xz \
    3581863e3cbcfd0fce0efc682ce7e9e93da96668a977791d356a26d2a7e9b17a zig-x86_64-linux-0.17.1
unpack https://github.com/neovim/neovim/releases/download/v0.12.6/nvim-linux-x86_64.tar.gz \
    474430d53e6264f6d6dd18db42d6dc9df3a1b56ca9e88a325bbf860e1a811d87 nvim-linux-x86_64

# Extended default palette values differ between libsixel releases. Build
# the public raw decoder and its allocator and status dependencies together.
unpack https://github.com/libsixel/libsixel/archive/refs/tags/v1.10.5.tar.gz \
    b6654928bd423f92e6da39eb1f40f10000ae2cc6247247fc1882dcff6acbdfc8 libsixel-1.10.5
mkdir -p sixel
echo '#define _POSIX_C_SOURCE 199309L' >sixel/config.h
sed 's/@PACKAGE_VERSION@/1.10.5/g;s/@LS_LTVERSION@/1:9:0/g;s/@PACKAGE_DESCRIPTION@/libsixel/g' \
    libsixel-1.10.5/include/sixel.h.in >sixel/sixel.h
cc -std=c99 -O2 -Isixel -shared -fPIC -Wl,-z,defs \
    libsixel-1.10.5/src/{fromsixel,allocator,status}.c -lm -o sixel/libsixel.so

# Keep Ratty's Git tags out of the library's version detection.
cd "$source_dir"
export GIT_CEILING_DIRECTORIES="$root" ZIG_GLOBAL_CACHE_DIR="$root/global"
"$root/zig-x86_64-linux-0.17.1/zig" build -Doptimize=ReleaseFast -Dsimd=true \
    -Dtarget=x86_64-linux-gnu -Dcpu=baseline --system "$root/$source_dir-deps" \
    --prefix "$root/install" --cache-dir "$root/cache"
