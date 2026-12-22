#!/usr/bin/env bash
# Source from the repository root with out and profile set by the caller.
if ! rustc --version >/dev/null 2>&1 && [[ -x "$HOME/.cargo/bin/rustc" ]]; then
    export PATH="$HOME/.cargo/bin:$PATH"
fi
../osc7501/tests/compat.sh "$PWD/$out/osc7501"
rustc --edition 2024 --crate-name osc7501 --crate-type rlib \
    "$out/osc7501/lib.rs" -o "$out/libosc7501.rlib"
sed -E '/^#!\[targets|^#\[total\]|^    (ensures|requires).*\}$/s/.*//; /^    ensures \{$/,/^    \}$/s/.*//' \
    experiments/wrap/src/lib.rt > "$out/wrap.rs"
rustc --edition 2024 "${profile[@]}" --crate-name wrap --crate-type rlib "$out/wrap.rs" -o "$out/libwrap.rlib"
rustc --edition 2024 --crate-name zip --crate-type rlib tools/zip.rs -o "$out/libzip.rlib"
flags=(--extern "zip=$out/libzip.rlib" --edition 2024 "${profile[@]}" -L "$out" --extern "wrap=$out/libwrap.rlib" --extern "osc7501=$out/libosc7501.rlib")
rustc "${flags[@]}" --crate-name ratty_vt --crate-type rlib vt/src/lib.rs -o "$out/libratty_vt.rlib"
