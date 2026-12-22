#!/usr/bin/env bash
# Source from the repository root with out and profile set by the caller.
if ! rustc --version >/dev/null 2>&1 && [[ -x "$HOME/.cargo/bin/rustc" ]]; then
    export PATH="$HOME/.cargo/bin:$PATH"
fi
common=(--edition 2024)
if [[ ${wasm:-false} == true ]]; then
    common+=(--target wasm32-unknown-unknown -C panic=abort)
fi
../osc7501/tests/compat.sh "$PWD/$out/osc7501"
if [[ ${wasm:-false} == true ]]; then
    # Omit the OSC binding's optional serde derives. Ratty exchanges raw event bytes.
    sed '/^#\[cfg_attr($/,/^)]$/d' "$out/osc7501/model.rs" > "$out/model.rs"
    mv "$out/model.rs" "$out/osc7501/model.rs"
fi
rustc "${common[@]}" --crate-name osc7501 --crate-type rlib \
    "$out/osc7501/lib.rs" -o "$out/libosc7501.rlib"
sed -E '/^#!\[targets|^#\[total\]|^    (ensures|requires).*\}$/s/.*//; /^    ensures \{$/,/^    \}$/s/.*//' \
    experiments/wrap/src/lib.rt > "$out/wrap.rs"
rustc "${common[@]}" "${profile[@]}" --crate-name wrap --crate-type rlib "$out/wrap.rs" -o "$out/libwrap.rlib"
if [[ ${wasm:-false} == true ]]; then
    cargo build --manifest-path wasm/Cargo.toml --locked --release \
        --target wasm32-unknown-unknown --target-dir "$out/cargo"
    deps="$out/cargo/wasm32-unknown-unknown/release"
    cp "$deps/libzip.rlib" "$out/libzip.rlib"
    common+=(-L "$deps/deps")
else
    rustc "${common[@]}" --crate-name zip --crate-type rlib tools/zip.rs -o "$out/libzip.rlib"
fi
flags=(--extern "zip=$out/libzip.rlib" "${common[@]}" "${profile[@]}" -L "$out" --extern "wrap=$out/libwrap.rlib" --extern "osc7501=$out/libosc7501.rlib")
rustc "${flags[@]}" --crate-name ratty_vt --crate-type rlib vt/src/lib.rs -o "$out/libratty_vt.rlib"
