#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
./abi/build.sh
out=build/abi
c++ -std=c++17 -Wall -Wextra -Werror -pedantic -x c++ -fsyntax-only "$out/ratty.h"
cc -std=c11 -Wall -Wextra -Werror -pedantic -I"$out" abi/test.c -L"$out" -lratty \
   -Wl,-rpath,'$ORIGIN' -o "$out/test"
nm -D --defined-only "$out/libratty.so.1" | awk '{print $3}' | LC_ALL=C sort >"$out/symbols"
diff -u abi/v1.symbols "$out/symbols"
"$out/test"
for compiler in cc c++; do
    "$compiler" -Wall -Wextra -Werror -pedantic -I"$out" abi/example.c -L"$out" -lratty \
        -Wl,-rpath,'$ORIGIN' -o "$out/example"
    test "$("$out/example")" = $'hello\nworld'
done
