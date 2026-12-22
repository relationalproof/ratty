#!/usr/bin/env bash
# Package the shared object that passed the C and differential tests.
set -euo pipefail
cd "$(dirname "$0")/.."
source abi/platform.sh
cp ABI.md LICENSE UNICODE-LICENSE.txt abi/example.c abi/v1.symbols build/abi/
tar -czf "build/ratty-abi1-$platform.tar.gz" -C build/abi \
    ABI.md LICENSE UNICODE-LICENSE.txt example.c v1.symbols ratty.h "$library"
