#!/usr/bin/env bash
# Test all native bindings against the library built by abi/check.sh.
set -euo pipefail
cd "$(dirname "$0")/.."
source abi/platform.sh
python3 -B bindings/check_api.py
lib=$PWD/$abi_dir
export RATTY_LIBRARY="$lib/$library" PYTHONPATH="$PWD/bindings/python"
export LD_LIBRARY_PATH="$lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
export DYLD_LIBRARY_PATH="$lib${DYLD_LIBRARY_PATH:+:$DYLD_LIBRARY_PATH}"
python3 -B bindings/python/test_ratty.py
python3 -B tests/live_pty.py
python3 -B bench/cross_input.py --abi
test "$(python3 -B examples/terminal.py python3 examples/query.py </dev/null)" = "ab OK"
RUSTFLAGS="-L native=$lib -C link-arg=-Wl,-rpath,$lib" cargo test --locked \
    --manifest-path bindings/rust/Cargo.toml --target-dir "$abi_dir/rust"
cd bindings/go
CGO_CFLAGS="-I$lib" CGO_LDFLAGS="-L$lib -Wl,-rpath,$lib" go test -count=1 ./...
