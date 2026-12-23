#!/usr/bin/env bash
# Experimental baseline executable builds. The separate Linux verdict remains mandatory.
set -euo pipefail
cd "$(dirname "$0")/.."
revision=31df3732e55aff4d35b4ae2a33853a5ecd2319e2
compiler=$PWD/../rattle/rattle/build/rattle
src=${RATTLE_NATIVE_SOURCE:-../rattle}
out=$PWD/build/cross
mkdir -p "$out"
if ! git -C "$src" cat-file -e "$revision^{commit}" 2>/dev/null; then
    src=$out/upstream
    git init -q "$src"
    git -C "$src" fetch --depth=1 https://github.com/RattleNative/rattle.git "$revision"
fi
# Never run bootstrap generation in a developer's checkout.
tree=$(mktemp -d "$out/source.XXXXXXXX")
trap 'rm -rf "$tree"' EXIT
git -C "$src" archive "$revision" | tar xf - -C "$tree"
backend=$tree/rattle
if [[ -z ${ANTT_BIN:-} ]]; then
    (cd "$tree/antt" && CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 \
        cargo build --locked --release -p antt --target-dir "$out/cargo")
    ANTT_BIN=$out/cargo/release/antt
fi
ANTT_BIN=$(realpath "$ANTT_BIN")
(
    cd "$backend"
    source bootstrap/steps.sh
    mkdir -p build/compiler/{backend/abi/tables/listings,cli/source-hash}/src
    {
        cat compiler/backend/abi/tables/listings/line.rt
        "$ANTT_BIN" nf --whole --no-cache compiler/backend/abi/tables/assembly/src/Print.antt text | tr -d '"'
    } >build/compiler/backend/abi/tables/listings/src/lib.rt
    hash_compiler | compiler/cli/source-hash/quote.sh >build/compiler/cli/source-hash/src/lib.rt
    mkdir -p build/{win,mac}
    compile "$compiler" build/win compiler/cli/bootstrap
    link "$compiler" build/win bootstrap
    cp build/win/bootstrap build/rattle

    # This package has separate library and CLI roots under one src directory.
    root() {
        if [[ "$1" == compiler/backend/aarch64/baseline:aarch64_baseline ]]; then
            echo compiler/backend/aarch64/baseline/src/lib.rt
        else
            ls "${1%:*}"/src/{lib,main}.rt "build/${1%:*}/src/lib.rt" 2>/dev/null || true
        fi
    }
    compile "$compiler" build/mac compiler/backend/aarch64/baseline:aarch64_baseline
    args=()
    for dep in core std aarch64_baseline; do
        args+=(--interface "build/mac/$dep.interface" --codegen-interface "build/mac/$dep.codegen-interface")
    done
    step "$compiler" build/mac rattle_arm64 object --baseline "${args[@]}" \
        compiler/backend/aarch64/baseline/src/main.rt
    link "$compiler" build/mac rattle_arm64
)
# The stage-one driver only emits baseline objects and MIR. Regenerate every
# dependency with it so object version checks stay enabled during Windows linking.
"${BAZEL:-../rattle/rattle/build/bazel}" build --override_module=rattle="$backend" \
    --jobs="${BAZEL_JOBS:-4}" --run_validations=false //replay:cross
inputs=bazel-bin/replay/cross
"$backend/build/rattle" link --target x86_64-windows --unproved --crate-name ratty_replay \
    --output "$out/ratty-replay.exe" "$inputs"/*.rto

# The AArch64 backend lowers the standard panic hook's dynamic trait table.
"$backend/build/mac/rattle_arm64" --crate-name ratty_replay "$inputs"/*.rtm \
    "$out/ratty-replay-macos-arm64"
chmod +x "$out/ratty-replay-macos-arm64"
file "$out"/ratty-replay*
cp ../osc7501/tests/fixtures/parse.json "$out/"
cp "$backend/NOTICE" "$out/RATTLE-NOTICE"
cp ../osc7501/LICENSE "$out/OSC7501-LICENSE"
(cd "$backend" && find library/third_party third_party -type f \
    \( -iname 'license*' -o -iname 'copying*' -o -iname 'notice*' \) -print0 | \
    tar --null -czf "$out/rattle-licenses.tar.gz" --files-from=-)
