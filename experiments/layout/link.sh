#!/usr/bin/env bash
# Run in the temporary directory populated by the Rattle export driver.
set -euo pipefail
src=$(cd "$(dirname "$0")" && pwd)
out=$1
lld="$(rustc --print sysroot)/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld"
exports=()
for name in clamp_cursor reflow_span resize_row image_budget clipped_span history_limit height_pull \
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
    exports+=("/export:ratty_layout_$name")
    cp "$name.x86" "$name.bin"
done
clang --target=x86_64-linux-gnu -c "$src/bridge.S" -o linux.o
"$lld" -flavor gnu -shared -z noexecstack -soname libratty_layout.so linux.o -o "$out/libratty_layout.so"
clang --target=x86_64-pc-windows-msvc -c "$src/bridge.S" -o win.obj
"$lld" -flavor link /dll /noentry /nodefaultlib /timestamp:0 "${exports[@]}" win.obj \
    "/out:$out/ratty_layout.dll" "/implib:$out/ratty_layout.lib"
for file in *.arm; do cp "$file" "${file%.arm}.bin"; done
clang --target=arm64-apple-macos11 -c "$src/bridge.S" -o darwin.o
"$lld" -flavor darwin -arch arm64 -platform_version macos 11 11 -dylib -adhoc_codesign \
    -needed_library "$src/libSystem.tbd" -install_name @rpath/libratty_layout.dylib darwin.o -o "$out/libratty_layout.dylib"
cp "$src/ratty_layout.h" "$out/"
# The hybrid ABI links the same bridge objects directly into the host library.
cp linux.o "$out/ratty_layout.linux.o"
cp darwin.o "$out/ratty_layout.macos.o"
cp win.obj "$out/ratty_layout.windows.obj"
