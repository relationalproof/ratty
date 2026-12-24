#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
./abi/build.sh
source abi/platform.sh
out=$abi_dir
c++ -std=c++17 -Wall -Wextra -Werror -pedantic -x c++ -fsyntax-only "$out/ratty.h"
cc -std=c11 -Wall -Wextra -Werror -pedantic -I"$out" abi/test.c -L"$out" -lratty \
   -Wl,-rpath,"$origin" -o "$out/test"
if [[ $(uname -s) == Darwin ]]; then
    nm -gUj "$out/$library" | sed 's/^_//' | LC_ALL=C sort >"$out/symbols"
else
    nm -D --defined-only "$out/$library" | awk '{print $3}' | LC_ALL=C sort >"$out/symbols"
fi
diff -u abi/v1.symbols "$out/symbols"
"$out/test"
for lang in c c++; do
    compiler=cc
    if [[ $lang == c++ ]]; then compiler=c++; fi
    "$compiler" -x "$lang" -Wall -Wextra -Werror -pedantic -I"$out" abi/example.c -L"$out" -lratty \
        -Wl,-rpath,"$origin" -o "$out/example"
    test "$("$out/example")" = $'hello\nworld'
done
cc -std=c11 -pthread -Wall -Wextra -Werror -pedantic -I"$out" abi/threads.c -L"$out" -lratty \
   -Wl,-rpath,"$origin" -o "$out/threads"
"$out/threads"
