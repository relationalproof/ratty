#!/usr/bin/env bash
# Package the shared object that passed the C and differential tests.
set -euo pipefail
cd "$(dirname "$0")/.."
source abi/platform.sh
cp ABI.md LICENSE UNICODE-LICENSE.txt abi/example.c abi/v1.symbols "$abi_dir/"
# Bash 3.2 treats empty arrays as unset under nounset on macOS.
files=(ABI.md LICENSE UNICODE-LICENSE.txt example.c v1.symbols ratty.h "$library")
if [[ ${RATTY_ABI_BACKEND:-rustc} == rattle ]]; then
    cp ../rattle/rattle/NOTICE "$abi_dir/RATTLE-NOTICE"
    cp ../rattle/rattle/LICENSE "$abi_dir/RATTLE-LICENSE"
    cp ../osc7501/LICENSE "$abi_dir/OSC7501-LICENSE"
    (cd ../rattle/rattle && find library/third_party third_party -type f \
        \( -iname 'license*' -o -iname 'copying*' -o -iname 'notice*' \) -print0 | \
        tar --null -czf - --files-from=-) >"$abi_dir/rattle-licenses.tar.gz"
    files+=(RATTLE-NOTICE RATTLE-LICENSE OSC7501-LICENSE rattle-licenses.tar.gz)
elif [[ ${RATTY_ABI_BACKEND:-rustc} == hybrid ]]; then
    out=$abi_dir
    source abi/hybrid-notices.sh
fi
tar -czf "build/ratty-abi1-$platform.tar.gz" -C "$abi_dir" "${files[@]}"
