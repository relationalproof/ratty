#!/usr/bin/env bash
# Package the shared object that passed the C and differential tests.
set -euo pipefail
cd "$(dirname "$0")/.."
tar -czf build/ratty-abi1-linux-x86_64.tar.gz ABI.md LICENSE UNICODE-LICENSE.txt \
    -C abi example.c v1.symbols -C ../build/abi ratty.h libratty.so.1
