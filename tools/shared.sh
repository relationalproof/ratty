#!/usr/bin/env bash
# Source from the repository root with out and profile set by the caller.
if ! rustc --version >/dev/null 2>&1 && [[ -x "$HOME/.cargo/bin/rustc" ]]; then
    export PATH="$HOME/.cargo/bin:$PATH"
fi
common=(--edition 2024)
if [[ ${wasm:-false} == true ]]; then
    portable_target=wasm32-unknown-unknown
    common+=(--target "$portable_target" -C panic=abort)
elif [[ ${windows:-false} == true ]]; then
    portable_target=x86_64-pc-windows-gnu
    common+=(--target "$portable_target")
fi
../osc7501/tests/compat.sh "$PWD/$out/osc7501"
if [[ ${wasm:-false} == true ]]; then
    # Omit the OSC binding's optional serde derives. Ratty exchanges raw event bytes.
    sed '/^#\[cfg_attr($/,/^)]$/d' "$out/osc7501/model.rs" > "$out/model.rs"
    mv "$out/model.rs" "$out/osc7501/model.rs"
fi
rustc "${common[@]}" --crate-name osc7501 --crate-type rlib \
    "$out/osc7501/lib.rs" -o "$out/libosc7501.rlib"
# Rattle requires an explicit Drop bound for generic row destruction.
# Rust permits dropping every owned value without that trait bound.
sed -E 's/<T: Drop>/<T>/g; /^#!\[targets|^ghost |^#\[total\]|^    (ensures|requires).*\}$/s/.*//; /^    ensures \{$/,/^    \}$/s/.*//' \
    experiments/wrap/src/lib.rt > "$out/wrap.rs"
wrap_source=$out/wrap.rs
if [[ -n ${hybrid_object:-} ]]; then
    test -s "$hybrid_object" || { echo "Build $hybrid_object with tools/cross.sh first" >&2; exit 1; }
    cp experiments/layout/hybrid.rs "$out/"
    wrap_source=$out/hybrid.rs
    # Xcode nm reads embedded LLVM bitcode before native symbols. The host
    # and Rust LLVM versions can differ, and this build does not use LTO.
    common+=(-C embed-bitcode=no)
fi
rustc "${common[@]}" "${profile[@]}" --crate-name wrap --crate-type rlib "$wrap_source" -o "$out/libwrap.rlib"
if [[ ${wasm:-false} == true || ${windows:-false} == true ]]; then
    # Both targets use the bounded Rust inflater. Keep unwind support for ABI 1.
    panic=abort
    if [[ ${windows:-false} == true ]]; then panic=unwind; fi
    CARGO_PROFILE_RELEASE_PANIC=$panic cargo build --manifest-path wasm/Cargo.toml --locked --release \
        --target "$portable_target" --target-dir "$out/cargo"
    deps="$out/cargo/$portable_target/release"
    cp "$deps/libzip.rlib" "$out/libzip.rlib"
    common+=(-L "$deps/deps")
else
    rustc "${common[@]}" --crate-name zip --crate-type rlib tools/zip.rs -o "$out/libzip.rlib"
fi
flags=(--extern "zip=$out/libzip.rlib" "${common[@]}" "${profile[@]}" -L "$out" --extern "wrap=$out/libwrap.rlib" --extern "osc7501=$out/libosc7501.rlib")
rustc "${flags[@]}" --crate-name ratty_vt --crate-type rlib vt/src/lib.rs -o "$out/libratty_vt.rlib"
if [[ -n ${hybrid_object:-} ]]; then
    # Check the actual VT archive so a portable fallback cannot silently pass.
    nm_tool=nm
    suffix=
    if [[ ${windows:-false} == true ]]; then
        nm_tool=x86_64-w64-mingw32-nm
        suffix=.exe
    fi
    "$nm_tool" -u "$out/libratty_vt.rlib" >"$out/undefined"
    for name in reflow_span resize_row history_limit height_pull image_budget clipped_span \
        report_cell wide_tail advance_origin source_span next_frame can_append_damage \
        erase_start erase_end reflow_extent frame_delay complete_loop loops_exhausted frame_elapsed \
        placement_offset select_frame restart_clock next_placement placement_rank trim_floor height_boundary spare_slots \
        reflow_advance damage_span placement_end \
        reflow_top reflow_skip damage_shift snapshot_supported snapshot_fits \
        history_fits pool_reuse reflow_capacity reflow_floor snapshot_limit \
        snapshot_margins snapshot_frame queue_fits repeat_source restore_wrap \
        triple_scalar hangul_index repeat_scalar snapshot_field snapshot_footer \
        snapshot_columns snapshot_style reflow_free reflow_inline reflow_target \
        legacy_mouse mouse_offset mouse_button \
        frame_insert frame_delete frame_inside \
        frame_overlap frame_gap next_nonzero \
        automatic_start image_lines frame_storage \
        selection_columns selection_step playback_state \
        keyboard_mask physical_ascii keypad_digit \
        kitty_number control_digit kitty_alternate \
        tracking_mode mouse_format cursor_shape \
        snapshot_body image_limit report_axis \
        move_up move_forward origin_position \
        left_step margin_pair inside_margin \
        edit_end down_limit \
        bitmap_shape bitmap_budget raw_channels \
        cell_metric crop_offset png_chunk \
        png_methods png_palette png_pass \
        png_components png_alpha sixel_color \
        sixel_values sixel_repeat sixel_aspect \
        sixel_run sixel_dots kitty_format \
        image_eviction transfer_slice \
        command_key signed_key literal_key \
        bank_images bank_placements automatic_parent \
        parent_key compact_cell padding_column \
        semantic_anchor dedicated_mode sgr_group \
        underline_variant indexed_color rgb_color \
        ansi_palette transfer_budget transfer_kind \
        animation_action image_ids \
        keypad_suffix function_suffix simple_key \
        control_null control_delete control_letter \
        kitty_operator kitty_modifier mouse_sgr \
        x10_button pixel_divisor paste_newline \
        zero_edit clipboard_selector clipboard_packet \
        mime_length grant_length clipboard_slot \
        clipboard_limit listing_space \
        ansi_mode fixed_reset private_default \
        tracking_selector format_selector single_count \
        pair_command relative_zero pair_parameters \
        snapshot_base primary_digit control_unit \
        control_literal control_mask pad_byte \
        pad_suffix cursor_suffix tilde_number \
        kitty_system kitty_navigation kitty_lock \
        legacy_byte punctuation_key backspace_mods \
        kitty_unshifted \
        prompt_break prompt_start prompt_input \
        prompt_output sgr_set sgr_clear \
        sgr_foreground sgr_background sgr_extended \
        palette_offset indexed_fields rgb_fields \
        hex_digit status_length sixel_parameter \
        sixel_row sixel_opaque named_image \
        kitty_reply reply_frame raw_dimensions \
        inflated_length raw_frame bitmap_action \
        image_range \
        height_growth height_shrink bottom_anchor \
        margin_end mode_state vertical_up \
        vertical_down absolute_row edit_cells \
        edit_lines erase_request paste_space \
        mouse_index legacy_function shift_scalar \
        kitty_numeric kitty_function physical_alnum \
        base64_padding alias_length delete_named \
        delete_position placement_matches delete_last_frame \
        replace_by_id \
        one_more_row full_region whole_row \
        horizontal_forward absolute_column tab_command \
        mode_burst dcs_interruption alternate_mode \
        cursor_escape capability_length osc_terminator \
        simple_physical system_physical operator_physical \
        navigation_physical modifier_physical frame_number \
        compose_extent animation_running implicit_placement \
        parent_cycle delete_layer external_medium \
        recheck_pins \
        bulk_growth scroll_count anchors_fit \
        reusable_rows stack_depth numeric_suffix \
        source_area clipped_anchor \
        steady_column trim_outside complete_height \
        spare_reset vertical_zoom first_deadline \
        event_suffix empty_modifier \
        height_ceiling tight_row reconcile_spares \
        retain_history loop_setting removable_frame \
        shifted_alternate modifier_field \
        source_rows saved_blank reflow_offset \
        pin_in_blanks legacy_spacing cell_append \
        text_selector edit_fits \
        growth_origin shrink_count direct_wrap \
        compact_spare reflow_height retained_line \
        unchanged_layers paired_layer; do
        grep -q "ratty_layout_${name}$" "$out/undefined"
    done
    flags+=(-C "link-arg=$hybrid_object")
    rustc "${flags[@]}" --crate-name ratty_vt --test vt/src/lib.rs -o "$out/unit$suffix"
    if [[ -z $suffix ]]; then "$out/unit"; fi
fi
