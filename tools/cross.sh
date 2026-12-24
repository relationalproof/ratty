#!/usr/bin/env bash
# Experimental baseline executable and layout library builds. The separate Linux verdict remains mandatory.
set -euo pipefail
cd "$(dirname "$0")/.."
revision=c631f5de14b44e4c90ad1e6e8c276925e4547c88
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
    # Select the library root before computing the compiler hash, too.
    root() {
        if [[ "$1" == compiler/backend/aarch64/baseline:aarch64_baseline ]]; then
            echo compiler/backend/aarch64/baseline/src/lib.rt
        else
            ls "${1%:*}"/src/{lib,main}.rt "build/${1%:*}/src/lib.rt" 2>/dev/null || true
        fi
    }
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
    --jobs="${BAZEL_JOBS:-4}" --run_validations=false //replay:cross //bench:cross //abi:cross
for pair in replay:replay bench:probe abi:check; do
    inputs=bazel-bin/${pair%:*}/cross
    name=${pair#*:}
    "$backend/build/rattle" link --target x86_64-windows --unproved --crate-name "ratty_$name" \
        --output "$out/ratty-$name.exe" "$inputs"/*.rto
    "$backend/build/mac/rattle_arm64" --crate-name "ratty_$name" "$inputs"/*.rtm \
        "$out/ratty-$name-macos-arm64"
    chmod +x "$out/ratty-$name-macos-arm64"
    file "$out/ratty-$name.exe" "$out/ratty-$name-macos-arm64"
done
cp ../osc7501/tests/fixtures/parse.json "$out/"
cp "$backend/NOTICE" "$out/RATTLE-NOTICE"
cp "$backend/LICENSE" "$out/RATTLE-LICENSE"
cp ../osc7501/LICENSE "$out/OSC7501-LICENSE"
(cd "$backend" && find library/third_party third_party -type f \
    \( -iname 'license*' -o -iname 'copying*' -o -iname 'notice*' \) -print0 | \
    tar --null -czf "$out/rattle-licenses.tar.gz" --files-from=-)

# Generate experimental C exports only after all executable builds. The
# isolated extension changes just the export driver's AArch64 backend.
layout=$PWD/experiments/layout
cp -L bazel-bin/replay/cross/wrap.rt{m,o} "$tree/"
(
    cd "$backend"
    source bootstrap/steps.sh
    patch --fuzz=0 compiler/backend/aarch64/baseline/src/lower.rt <"$layout/leaf.patch"
    root() { echo compiler/backend/aarch64/baseline/src/lib.rt; }
    source_step "$compiler" build/mac compiler/backend/aarch64/baseline:aarch64_baseline object
    mv build/mac/rattle_arm64.object build/
    args=()
    for dep in core std base object pool file_header codegen aarch64_baseline; do
        args+=(--interface "build/mac/$dep.interface" --codegen-interface "build/mac/$dep.codegen-interface")
    done
    step "$compiler" build/mac layout_export object --baseline "${args[@]}" "$layout/export.rt"
    link "$compiler" build/mac layout_export
    cd "$tree"
    "$backend/build/mac/layout_export"
    bash "$layout/link.sh" "$out"
)
cc -Wall -Wextra -Werror "$layout/smoke.c" -L"$out" -lratty_layout -o "$tree/smoke"
LD_LIBRARY_PATH="$out" "$tree/smoke"
python3 -B "$layout/test.py"
