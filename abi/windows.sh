#!/usr/bin/env bash
# Cross-compile ABI 1 and its C consumers on Linux with the Rust GNU target.
set -euo pipefail
cd "$(dirname "$0")/.."
out=build/windows
mkdir -p "$out"
profile=(-O)
windows=true
source tools/shared.sh
rustc "${flags[@]}" --extern "ratty_vt=$out/libratty_vt.rlib" --crate-name ratty \
    --crate-type cdylib -C strip=symbols abi/lib.rs -o "$out/ratty.dll"
llvm-readobj --coff-exports "$out/ratty.dll" | awk '/Name:/ {print $2}' | LC_ALL=C sort >"$out/symbols"
diff -u abi/v1.symbols "$out/symbols"
cp abi/{ratty.h,v1.symbols,example.c} ABI.md LICENSE UNICODE-LICENSE.txt wasm/NOTICE "$out/"
for program in test example; do
    x86_64-w64-mingw32-gcc -std=c11 -Wall -Wextra -Werror -pedantic -I"$out" \
        "abi/$program.c" -L"$out" -lratty -o "$out/$program.exe"
done
tar -czf build/ratty-abi1-windows-x86_64.tar.gz -C "$out" \
    ratty.dll libratty.dll.a ratty.h v1.symbols example.c ABI.md LICENSE UNICODE-LICENSE.txt NOTICE
