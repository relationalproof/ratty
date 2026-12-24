#!/usr/bin/env bash
# Cross-compile ABI 1 and its C consumers on Linux with the Rust GNU target.
set -euo pipefail
cd "$(dirname "$0")/.."
case "${RATTY_ABI_BACKEND:-rustc}" in
    rustc) out=build/windows; platform=windows-x86_64 ;;
    hybrid)
        hybrid_object=build/cross/ratty_layout.windows.obj
        out=build/windows-hybrid
        platform=hybrid-windows-x86_64
        ;;
    *) echo "Expected RATTY_ABI_BACKEND=rustc or hybrid on Windows" >&2; exit 1 ;;
esac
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
files=(ratty.dll libratty.dll.a ratty.h v1.symbols example.c ABI.md LICENSE UNICODE-LICENSE.txt NOTICE)
if [[ ${RATTY_ABI_BACKEND:-rustc} == hybrid ]]; then
    source abi/hybrid-notices.sh
fi
tar -czf "build/ratty-abi1-$platform.tar.gz" -C "$out" "${files[@]}"
