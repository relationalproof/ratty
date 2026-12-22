#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
./wasm/build.sh
node bindings/js/test.mjs
source abi/platform.sh
RATTY_LIBRARY="$PWD/build/abi/$library" PYTHONPATH=bindings/python python3 -B wasm/exchange.py
out=build/wasm/site
mkdir -p "$out"
cp build/wasm/ratty.wasm bindings/js/{ratty.mjs,demo.html} LICENSE UNICODE-LICENSE.txt wasm/NOTICE "$out"
python3 wasm/browser.py "$out"
tar -czf build/ratty-wasm.tar.gz -C "$out" ratty.wasm ratty.mjs demo.html LICENSE UNICODE-LICENSE.txt NOTICE
