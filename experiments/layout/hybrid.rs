//! ABI 1 uses the native bridge for 290 layout operations. Keep the remaining
//! model functions in the same portable module as the regular rustc build.
#[allow(dead_code)]
mod portable {
    include!("wrap.rs");
}
pub use portable::*;

// The bridge guards empty dimensions and accepts the full scalar ranges.
// The only pointer is the exclusive, synchronous borrow in height_pull.
unsafe extern "C" {
    #[link_name = "ratty_layout_reflow_span"]
    pub safe fn reflow_span(remaining: u16, free: u16) -> u16;
    #[link_name = "ratty_layout_resize_row"]
    pub safe fn resize_row(absolute: u64, first: u64, rows: u64) -> u64;
    #[link_name = "ratty_layout_history_limit"]
    pub safe fn history_limit(lines: u64, page: u64) -> u64;
    #[link_name = "ratty_layout_height_pull"]
    pub safe fn height_pull(history: &mut u64, growth: u64, bottom: u8) -> u64;
    #[link_name = "ratty_layout_image_budget"]
    pub safe fn image_budget(limit: u64, used: u64) -> u64;
    #[link_name = "ratty_layout_clipped_span"]
    pub safe fn clipped_span(start: u32, length: u32, extent: u32) -> u32;
    #[link_name = "ratty_layout_report_cell"]
    pub safe fn report_cell(index: u16, count: u16) -> u16;
    #[link_name = "ratty_layout_wide_tail"]
    pub safe fn wide_tail(head: u16, columns: u16) -> u16;
    #[link_name = "ratty_layout_advance_origin"]
    pub safe fn advance_origin(first: u64, rows: u64) -> u64;
    #[link_name = "ratty_layout_source_span"]
    pub safe fn source_span(requested: u32, available: u32) -> u32;
    #[link_name = "ratty_layout_next_frame"]
    pub safe fn next_frame(current: u32, count: u32, repeat: bool) -> u32;
    #[link_name = "ratty_layout_can_append_damage"]
    pub safe fn can_append_damage(used: u64) -> bool;
    #[link_name = "ratty_layout_erase_start"]
    pub safe fn erase_start(start: u16, tail: bool) -> u16;
    #[link_name = "ratty_layout_erase_end"]
    pub safe fn erase_end(end: u16, columns: u16, head: bool) -> u16;
    #[link_name = "ratty_layout_reflow_extent"]
    pub safe fn reflow_extent(content: u16, active: u16, saved: u16) -> u16;
    #[link_name = "ratty_layout_complete_loop"]
    pub safe fn complete_loop(completed: u32) -> u32;
    #[link_name = "ratty_layout_loops_exhausted"]
    pub safe fn loops_exhausted(completed: u32, limit: u32) -> bool;
    #[link_name = "ratty_layout_frame_elapsed"]
    pub safe fn frame_elapsed(previous: u32, delta: u32) -> u32;
    #[link_name = "ratty_layout_height_boundary"]
    pub safe fn height_boundary(history: u32, retained: u32, rows: u32) -> u64;
    #[link_name = "ratty_layout_spare_slots"]
    pub safe fn spare_slots(limit: u64, history: u64, pooled: u64) -> u64;
    #[link_name = "ratty_layout_reflow_advance"]
    pub safe fn reflow_advance(offset: u16, count: u16, end: u16) -> u16;
    #[link_name = "ratty_layout_damage_span"]
    pub safe fn damage_span(rows: u16, base: u16) -> u16;
    #[link_name = "ratty_layout_placement_end"]
    pub safe fn placement_end(pixels: u32, offset: u32) -> u32;
    #[link_name = "ratty_layout_reflow_top"]
    pub safe fn reflow_top(total: u64, height: u64) -> u64;
    #[link_name = "ratty_layout_reflow_skip"]
    pub safe fn reflow_skip(top: u64, first: u64) -> u64;
    #[link_name = "ratty_layout_damage_shift"]
    pub safe fn damage_shift(bit: u16) -> u16;
    #[link_name = "ratty_layout_snapshot_supported"]
    pub safe fn snapshot_supported(version: u16, ceiling: u16) -> bool;
    #[link_name = "ratty_layout_snapshot_fits"]
    pub safe fn snapshot_fits(used: u64, payload: u64, limit: u64) -> bool;
    #[link_name = "ratty_layout_history_fits"]
    pub safe fn history_fits(lines: u64, rows: u64, capacity: u64) -> bool;
    #[link_name = "ratty_layout_pool_reuse"]
    pub safe fn pool_reuse(ready: u64, present: u64, target: u64) -> u64;
    #[link_name = "ratty_layout_reflow_capacity"]
    pub safe fn reflow_capacity(source: u64, history: u64, rows: u64) -> u64;
    #[link_name = "ratty_layout_reflow_floor"]
    pub safe fn reflow_floor(emitted: u64, height: u64, extent: u64) -> u64;
    #[link_name = "ratty_layout_snapshot_limit"]
    pub safe fn snapshot_limit(requested: u64) -> u64;
    #[link_name = "ratty_layout_snapshot_margins"]
    pub safe fn snapshot_margins(top: u16, bottom: u16, rows: u16) -> bool;
    #[link_name = "ratty_layout_snapshot_frame"]
    pub safe fn snapshot_frame(index: u64, count: u64) -> bool;
    #[link_name = "ratty_layout_queue_fits"]
    pub safe fn queue_fits(used: u64, added: u64) -> bool;
    #[link_name = "ratty_layout_repeat_source"]
    pub safe fn repeat_source(x: u16, pending: u16) -> u32;
    #[link_name = "ratty_layout_restore_wrap"]
    pub safe fn restore_wrap(x: u16, cols: u16, pending: u16) -> bool;
    #[link_name = "ratty_layout_triple_scalar"]
    pub safe fn triple_scalar(cp: u32) -> bool;
    #[link_name = "ratty_layout_hangul_index"]
    pub safe fn hangul_index(cp: u32) -> u32;
    #[link_name = "ratty_layout_repeat_scalar"]
    pub safe fn repeat_scalar(cp: u32) -> bool;
    #[link_name = "ratty_layout_snapshot_field"]
    pub safe fn snapshot_field(len: u64, limit: u64, unread: u64) -> bool;
    #[link_name = "ratty_layout_snapshot_footer"]
    pub safe fn snapshot_footer(body: u64, limit: u64) -> bool;
    #[link_name = "ratty_layout_snapshot_columns"]
    pub safe fn snapshot_columns(left: u16, right: u16, cols: u16) -> bool;
    #[link_name = "ratty_layout_snapshot_style"]
    pub safe fn snapshot_style(flags: u16, underline: u16) -> bool;
    #[link_name = "ratty_layout_reflow_free"]
    pub safe fn reflow_free(cols: u16, offset: u16) -> u16;
    #[link_name = "ratty_layout_reflow_inline"]
    pub safe fn reflow_inline(offset: u16, extent: u16, cols: u16) -> bool;
    #[link_name = "ratty_layout_reflow_target"]
    pub safe fn reflow_target(row: u32, spare: u32) -> u64;
    #[link_name = "ratty_layout_legacy_mouse"]
    pub safe fn legacy_mouse(col: u16, row: u16) -> bool;
    #[link_name = "ratty_layout_mouse_offset"]
    pub safe fn mouse_offset(value: u16) -> u32;
    #[link_name = "ratty_layout_mouse_button"]
    pub safe fn mouse_button(n: u16) -> u16;
    #[link_name = "ratty_layout_frame_insert"]
    pub safe fn frame_insert(n: u64, count: u64) -> u64;
    #[link_name = "ratty_layout_frame_delete"]
    pub safe fn frame_delete(n: u64, count: u64) -> u64;
    #[link_name = "ratty_layout_frame_inside"]
    pub safe fn frame_inside(offset: u32, width: u32, bound: u32) -> bool;
    #[link_name = "ratty_layout_frame_overlap"]
    pub safe fn frame_overlap(a: u32, b: u32, width: u32) -> bool;
    #[link_name = "ratty_layout_frame_gap"]
    pub safe fn frame_gap(raw: u32) -> u32;
    #[link_name = "ratty_layout_next_nonzero"]
    pub safe fn next_nonzero(id: u32) -> u32;
    #[link_name = "ratty_layout_automatic_start"]
    pub safe fn automatic_start(id: u32) -> u32;
    #[link_name = "ratty_layout_image_lines"]
    pub safe fn image_lines(rows: u32, wrap: u32, limit: u32) -> u32;
    #[link_name = "ratty_layout_frame_storage"]
    pub safe fn frame_storage(used: u64, bytes: u64, available: u64) -> bool;
    #[link_name = "ratty_layout_selection_columns"]
    pub safe fn selection_columns(a: u16, b: u16, cols: u16) -> bool;
    #[link_name = "ratty_layout_selection_step"]
    pub safe fn selection_step(index: u64, target: u64) -> u64;
    #[link_name = "ratty_layout_playback_state"]
    pub safe fn playback_state(state: u32) -> bool;
    #[link_name = "ratty_layout_keyboard_mask"]
    pub safe fn keyboard_mask(flags: u16) -> bool;
    #[link_name = "ratty_layout_physical_ascii"]
    pub safe fn physical_ascii(key: u16) -> u16;
    #[link_name = "ratty_layout_keypad_digit"]
    pub safe fn keypad_digit(key: u16) -> u16;
    #[link_name = "ratty_layout_kitty_number"]
    pub safe fn kitty_number(key: u16) -> u16;
    #[link_name = "ratty_layout_control_digit"]
    pub safe fn control_digit(byte: u16) -> u16;
    #[link_name = "ratty_layout_kitty_alternate"]
    pub safe fn kitty_alternate(code: u32) -> bool;
    #[link_name = "ratty_layout_tracking_mode"]
    pub safe fn tracking_mode(mode: u16) -> bool;
    #[link_name = "ratty_layout_mouse_format"]
    pub safe fn mouse_format(mode: u16) -> bool;
    #[link_name = "ratty_layout_cursor_shape"]
    pub safe fn cursor_shape(shape: u16) -> bool;
    #[link_name = "ratty_layout_snapshot_body"]
    pub safe fn snapshot_body(length: u64) -> u64;
    #[link_name = "ratty_layout_image_limit"]
    pub safe fn image_limit(limit: u64, maximum: u64) -> bool;
    #[link_name = "ratty_layout_report_axis"]
    pub safe fn report_axis(at: u16, origin: u16) -> u32;
    #[link_name = "ratty_layout_move_up"]
    pub safe fn move_up(row: u16, top: u16, count: u16) -> u16;
    #[link_name = "ratty_layout_move_forward"]
    pub safe fn move_forward(at: u16, count: u16, edge: u16) -> u16;
    #[link_name = "ratty_layout_origin_position"]
    pub safe fn origin_position(n: u16, origin: u16, edge: u16) -> u16;
    #[link_name = "ratty_layout_left_step"]
    pub safe fn left_step(col: u16, home: u16, count: u16) -> u16;
    #[link_name = "ratty_layout_margin_pair"]
    pub safe fn margin_pair(first: u16, last: u16, size: u16) -> bool;
    #[link_name = "ratty_layout_inside_margin"]
    pub safe fn inside_margin(at: u16, low: u16, high: u16) -> bool;
    #[link_name = "ratty_layout_edit_end"]
    pub safe fn edit_end(start: u16, count: u16, edge: u16) -> u32;
    #[link_name = "ratty_layout_down_limit"]
    pub safe fn down_limit(row: u16, bottom: u16, edge: u16) -> u16;
    #[link_name = "ratty_layout_bitmap_shape"]
    pub safe fn bitmap_shape(width: u32, height: u32) -> bool;
    #[link_name = "ratty_layout_bitmap_budget"]
    pub safe fn bitmap_budget(bytes: u64, limit: u64) -> bool;
    #[link_name = "ratty_layout_raw_channels"]
    pub safe fn raw_channels(channels: u16) -> bool;
    #[link_name = "ratty_layout_cell_metric"]
    pub safe fn cell_metric(pixels: u32) -> u32;
    #[link_name = "ratty_layout_crop_offset"]
    pub safe fn crop_offset(offset: u32, extent: u32) -> u32;
    #[link_name = "ratty_layout_png_chunk"]
    pub safe fn png_chunk(length: u64, available: u64) -> bool;
    #[link_name = "ratty_layout_png_methods"]
    pub safe fn png_methods(compression: u16, filter: u16, interlace: u16) -> bool;
    #[link_name = "ratty_layout_png_palette"]
    pub safe fn png_palette(kind: u64, length: u64) -> bool;
    #[link_name = "ratty_layout_png_pass"]
    pub safe fn png_pass(extent: u32, start: u32) -> u32;
    #[link_name = "ratty_layout_png_components"]
    pub safe fn png_components(kind: u16, depth: u16) -> u16;
    #[link_name = "ratty_layout_png_alpha"]
    pub safe fn png_alpha(kind: u64, length: u64, entries: u64) -> bool;
    #[link_name = "ratty_layout_sixel_color"]
    pub safe fn sixel_color(mode: u32, first: u32) -> bool;
    #[link_name = "ratty_layout_sixel_values"]
    pub safe fn sixel_values(second: u32, third: u32) -> bool;
    #[link_name = "ratty_layout_sixel_repeat"]
    pub safe fn sixel_repeat(count: u32) -> u32;
    #[link_name = "ratty_layout_sixel_aspect"]
    pub safe fn sixel_aspect(mode: u32) -> u32;
    #[link_name = "ratty_layout_sixel_run"]
    pub safe fn sixel_run(end: u64, steps: u64) -> bool;
    #[link_name = "ratty_layout_sixel_dots"]
    pub safe fn sixel_dots(byte: u16) -> u16;
    #[link_name = "ratty_layout_kitty_format"]
    pub safe fn kitty_format(code: u32) -> u32;
    #[link_name = "ratty_layout_image_eviction"]
    pub safe fn image_eviction(total: u64, limit: u64, count: u64) -> bool;
    #[link_name = "ratty_layout_transfer_slice"]
    pub safe fn transfer_slice(offset: u64, count: u64, available: u64) -> bool;
    #[link_name = "ratty_layout_command_key"]
    pub safe fn command_key(key: u16) -> bool;
    #[link_name = "ratty_layout_signed_key"]
    pub safe fn signed_key(key: u16) -> bool;
    #[link_name = "ratty_layout_literal_key"]
    pub safe fn literal_key(key: u64, length: u64) -> bool;
    #[link_name = "ratty_layout_bank_images"]
    pub safe fn bank_images(count: u16) -> bool;
    #[link_name = "ratty_layout_bank_placements"]
    pub safe fn bank_placements(count: u64) -> bool;
    #[link_name = "ratty_layout_automatic_parent"]
    pub safe fn automatic_parent(parent: u32, named: u32) -> bool;
    #[link_name = "ratty_layout_parent_key"]
    pub safe fn parent_key(internal: u32, parent: u32, named: u32) -> bool;
    #[link_name = "ratty_layout_compact_cell"]
    pub safe fn compact_cell(kind: u32, scalar: u32) -> bool;
    #[link_name = "ratty_layout_padding_column"]
    pub safe fn padding_column(x: u16, cols: u16) -> bool;
    #[link_name = "ratty_layout_semantic_anchor"]
    pub safe fn semantic_anchor(anchor: u16) -> bool;
    #[link_name = "ratty_layout_dedicated_mode"]
    pub safe fn dedicated_mode(mode: u16) -> bool;
    #[link_name = "ratty_layout_sgr_group"]
    pub safe fn sgr_group(code: u16) -> bool;
    #[link_name = "ratty_layout_underline_variant"]
    pub safe fn underline_variant(variant: u16) -> u16;
    #[link_name = "ratty_layout_indexed_color"]
    pub safe fn indexed_color(index: u16) -> bool;
    #[link_name = "ratty_layout_rgb_color"]
    pub safe fn rgb_color(red: u16, green: u16, blue: u16) -> bool;
    #[link_name = "ratty_layout_ansi_palette"]
    pub safe fn ansi_palette(code: u16) -> u16;
    #[link_name = "ratty_layout_transfer_budget"]
    pub safe fn transfer_budget(staged: u64, incoming: u64) -> bool;
    #[link_name = "ratty_layout_transfer_kind"]
    pub safe fn transfer_kind(action: u16) -> u16;
    #[link_name = "ratty_layout_animation_action"]
    pub safe fn animation_action(action: u32, deletion: u32) -> bool;
    #[link_name = "ratty_layout_image_ids"]
    pub safe fn image_ids(id: u32, number: u32) -> bool;
    #[link_name = "ratty_layout_keypad_suffix"]
    pub safe fn keypad_suffix(key: u16) -> u16;
    #[link_name = "ratty_layout_function_suffix"]
    pub safe fn function_suffix(key: u16) -> u16;
    #[link_name = "ratty_layout_simple_key"]
    pub safe fn simple_key(code: u16) -> u16;
    #[link_name = "ratty_layout_control_null"]
    pub safe fn control_null(code: u16) -> bool;
    #[link_name = "ratty_layout_control_delete"]
    pub safe fn control_delete(code: u16) -> bool;
    #[link_name = "ratty_layout_control_letter"]
    pub safe fn control_letter(code: u16) -> bool;
    #[link_name = "ratty_layout_kitty_operator"]
    pub safe fn kitty_operator(code: u16) -> u16;
    #[link_name = "ratty_layout_kitty_modifier"]
    pub safe fn kitty_modifier(code: u16) -> u16;
    #[link_name = "ratty_layout_mouse_sgr"]
    pub safe fn mouse_sgr(code: u16) -> bool;
    #[link_name = "ratty_layout_x10_button"]
    pub safe fn x10_button(button: u16) -> bool;
    #[link_name = "ratty_layout_pixel_divisor"]
    pub safe fn pixel_divisor(pixels: u32) -> u32;
    #[link_name = "ratty_layout_paste_newline"]
    pub safe fn paste_newline(code: u16) -> bool;
    #[link_name = "ratty_layout_zero_edit"]
    pub safe fn zero_edit(code: u16) -> bool;
    #[link_name = "ratty_layout_clipboard_selector"]
    pub safe fn clipboard_selector(length: u64) -> bool;
    #[link_name = "ratty_layout_clipboard_packet"]
    pub safe fn clipboard_packet(length: u64) -> bool;
    #[link_name = "ratty_layout_mime_length"]
    pub safe fn mime_length(length: u64) -> bool;
    #[link_name = "ratty_layout_grant_length"]
    pub safe fn grant_length(length: u64) -> bool;
    #[link_name = "ratty_layout_clipboard_slot"]
    pub safe fn clipboard_slot(used: u64) -> bool;
    #[link_name = "ratty_layout_clipboard_limit"]
    pub safe fn clipboard_limit(requested: u64) -> u64;
    #[link_name = "ratty_layout_listing_space"]
    pub safe fn listing_space(used: u64, length: u64) -> bool;
    #[link_name = "ratty_layout_ansi_mode"]
    pub safe fn ansi_mode(code: u16) -> bool;
    #[link_name = "ratty_layout_fixed_reset"]
    pub safe fn fixed_reset(code: u16) -> bool;
    #[link_name = "ratty_layout_private_default"]
    pub safe fn private_default(code: u16) -> bool;
    #[link_name = "ratty_layout_tracking_selector"]
    pub safe fn tracking_selector(code: u16) -> bool;
    #[link_name = "ratty_layout_format_selector"]
    pub safe fn format_selector(code: u16) -> bool;
    #[link_name = "ratty_layout_single_count"]
    pub safe fn single_count(code: u16) -> bool;
    #[link_name = "ratty_layout_pair_command"]
    pub safe fn pair_command(code: u16) -> bool;
    #[link_name = "ratty_layout_relative_zero"]
    pub safe fn relative_zero(code: u16) -> bool;
    #[link_name = "ratty_layout_pair_parameters"]
    pub safe fn pair_parameters(separators: u64, trailing: u64) -> bool;
    #[link_name = "ratty_layout_snapshot_base"]
    pub safe fn snapshot_base(version: u16) -> bool;
    #[link_name = "ratty_layout_primary_digit"]
    pub safe fn primary_digit(code: u16) -> bool;
    #[link_name = "ratty_layout_control_unit"]
    pub safe fn control_unit(code: u16) -> bool;
    #[link_name = "ratty_layout_control_literal"]
    pub safe fn control_literal(code: u16) -> bool;
    #[link_name = "ratty_layout_control_mask"]
    pub safe fn control_mask(code: u16) -> bool;
    #[link_name = "ratty_layout_pad_byte"]
    pub safe fn pad_byte(code: u16) -> u16;
    #[link_name = "ratty_layout_pad_suffix"]
    pub safe fn pad_suffix(code: u16) -> u16;
    #[link_name = "ratty_layout_cursor_suffix"]
    pub safe fn cursor_suffix(code: u16) -> u16;
    #[link_name = "ratty_layout_tilde_number"]
    pub safe fn tilde_number(code: u16) -> u16;
    #[link_name = "ratty_layout_kitty_system"]
    pub safe fn kitty_system(code: u16) -> u16;
    #[link_name = "ratty_layout_kitty_navigation"]
    pub safe fn kitty_navigation(code: u16) -> u16;
    #[link_name = "ratty_layout_kitty_lock"]
    pub safe fn kitty_lock(code: u16) -> bool;
    #[link_name = "ratty_layout_legacy_byte"]
    pub safe fn legacy_byte(code: u16) -> u16;
    #[link_name = "ratty_layout_punctuation_key"]
    pub safe fn punctuation_key(code: u16) -> u16;
    #[link_name = "ratty_layout_backspace_mods"]
    pub safe fn backspace_mods(code: u16) -> bool;
    #[link_name = "ratty_layout_kitty_unshifted"]
    pub safe fn kitty_unshifted(code: u16) -> bool;
    #[link_name = "ratty_layout_prompt_break"]
    pub safe fn prompt_break(code: u16) -> bool;
    #[link_name = "ratty_layout_prompt_start"]
    pub safe fn prompt_start(code: u16) -> bool;
    #[link_name = "ratty_layout_prompt_input"]
    pub safe fn prompt_input(code: u16) -> bool;
    #[link_name = "ratty_layout_prompt_output"]
    pub safe fn prompt_output(code: u16) -> bool;
    #[link_name = "ratty_layout_sgr_set"]
    pub safe fn sgr_set(code: u16) -> u16;
    #[link_name = "ratty_layout_sgr_clear"]
    pub safe fn sgr_clear(code: u16) -> u16;
    #[link_name = "ratty_layout_sgr_foreground"]
    pub safe fn sgr_foreground(code: u16) -> bool;
    #[link_name = "ratty_layout_sgr_background"]
    pub safe fn sgr_background(code: u16) -> bool;
    #[link_name = "ratty_layout_sgr_extended"]
    pub safe fn sgr_extended(code: u16) -> bool;
    #[link_name = "ratty_layout_palette_offset"]
    pub safe fn palette_offset(index: u16) -> u16;
    #[link_name = "ratty_layout_indexed_fields"]
    pub safe fn indexed_fields(kind: u64, count: u64) -> bool;
    #[link_name = "ratty_layout_rgb_fields"]
    pub safe fn rgb_fields(kind: u64, count: u64) -> bool;
    #[link_name = "ratty_layout_hex_digit"]
    pub safe fn hex_digit(digit: u16) -> u16;
    #[link_name = "ratty_layout_status_length"]
    pub safe fn status_length(length: u64) -> bool;
    #[link_name = "ratty_layout_sixel_parameter"]
    pub safe fn sixel_parameter(value: u32) -> bool;
    #[link_name = "ratty_layout_sixel_row"]
    pub safe fn sixel_row(value: u32) -> bool;
    #[link_name = "ratty_layout_sixel_opaque"]
    pub safe fn sixel_opaque(background: u32) -> bool;
    #[link_name = "ratty_layout_named_image"]
    pub safe fn named_image(id: u32, number: u32) -> bool;
    #[link_name = "ratty_layout_kitty_reply"]
    pub safe fn kitty_reply(quiet: u32, success: u32) -> bool;
    #[link_name = "ratty_layout_reply_frame"]
    pub safe fn reply_frame(action: u32, frame: u32) -> bool;
    #[link_name = "ratty_layout_raw_dimensions"]
    pub safe fn raw_dimensions(width: u32, height: u32) -> bool;
    #[link_name = "ratty_layout_inflated_length"]
    pub safe fn inflated_length(length: u64) -> bool;
    #[link_name = "ratty_layout_raw_frame"]
    pub safe fn raw_frame(format: u32, action: u32) -> bool;
    #[link_name = "ratty_layout_bitmap_action"]
    pub safe fn bitmap_action(code: u16) -> bool;
    #[link_name = "ratty_layout_image_range"]
    pub safe fn image_range(id: u32, first: u32, last: u32) -> bool;
    #[link_name = "ratty_layout_height_growth"]
    pub safe fn height_growth(old: u64, rows: u64, previous: u64) -> bool;
    #[link_name = "ratty_layout_height_shrink"]
    pub safe fn height_shrink(old: u64, rows: u64, free: u64) -> bool;
    #[link_name = "ratty_layout_bottom_anchor"]
    pub safe fn bottom_anchor(row: u32, height: u32) -> bool;
    #[link_name = "ratty_layout_margin_end"]
    pub safe fn margin_end(value: u16, size: u16) -> u16;
    #[link_name = "ratty_layout_mode_state"]
    pub safe fn mode_state(enabled: u16) -> u16;
    #[link_name = "ratty_layout_vertical_up"]
    pub safe fn vertical_up(code: u16) -> bool;
    #[link_name = "ratty_layout_vertical_down"]
    pub safe fn vertical_down(code: u16) -> bool;
    #[link_name = "ratty_layout_absolute_row"]
    pub safe fn absolute_row(code: u16) -> bool;
    #[link_name = "ratty_layout_edit_cells"]
    pub safe fn edit_cells(code: u16) -> bool;
    #[link_name = "ratty_layout_edit_lines"]
    pub safe fn edit_lines(code: u16) -> bool;
    #[link_name = "ratty_layout_erase_request"]
    pub safe fn erase_request(op: u16, mode: u16) -> bool;
    #[link_name = "ratty_layout_paste_space"]
    pub safe fn paste_space(code: u16) -> bool;
    #[link_name = "ratty_layout_mouse_index"]
    pub safe fn mouse_index(value: u32) -> u32;
    #[link_name = "ratty_layout_legacy_function"]
    pub safe fn legacy_function(key: u16, mods: u16) -> bool;
    #[link_name = "ratty_layout_shift_scalar"]
    pub safe fn shift_scalar(scalar: u32) -> bool;
    #[link_name = "ratty_layout_kitty_numeric"]
    pub safe fn kitty_numeric(code: u16) -> bool;
    #[link_name = "ratty_layout_kitty_function"]
    pub safe fn kitty_function(code: u16) -> bool;
    #[link_name = "ratty_layout_physical_alnum"]
    pub safe fn physical_alnum(code: u16) -> bool;
    #[link_name = "ratty_layout_base64_padding"]
    pub safe fn base64_padding(padding: u64, residue: u64) -> bool;
    #[link_name = "ratty_layout_alias_length"]
    pub safe fn alias_length(length: u64) -> bool;
    #[link_name = "ratty_layout_delete_named"]
    pub safe fn delete_named(code: u16) -> bool;
    #[link_name = "ratty_layout_delete_position"]
    pub safe fn delete_position(code: u16) -> bool;
    #[link_name = "ratty_layout_placement_matches"]
    pub safe fn placement_matches(wanted: u32, actual: u32) -> bool;
    #[link_name = "ratty_layout_delete_last_frame"]
    pub safe fn delete_last_frame(frames: u64, selector: u64) -> bool;
    #[link_name = "ratty_layout_replace_by_id"]
    pub safe fn replace_by_id(kind: u32, number: u32) -> bool;
    #[link_name = "ratty_layout_one_more_row"]
    pub safe fn one_more_row(smaller: u64, larger: u64) -> bool;
    #[link_name = "ratty_layout_full_region"]
    pub safe fn full_region(top: u16, bottom: u16, rows: u16) -> bool;
    #[link_name = "ratty_layout_whole_row"]
    pub safe fn whole_row(start: u16, end: u16, cols: u16) -> bool;
    #[link_name = "ratty_layout_horizontal_forward"]
    pub safe fn horizontal_forward(code: u16) -> bool;
    #[link_name = "ratty_layout_absolute_column"]
    pub safe fn absolute_column(code: u16) -> bool;
    #[link_name = "ratty_layout_tab_command"]
    pub safe fn tab_command(code: u16) -> bool;
    #[link_name = "ratty_layout_mode_burst"]
    pub safe fn mode_burst(code: u16) -> bool;
    #[link_name = "ratty_layout_dcs_interruption"]
    pub safe fn dcs_interruption(code: u16) -> bool;
    #[link_name = "ratty_layout_alternate_mode"]
    pub safe fn alternate_mode(code: u16) -> bool;
    #[link_name = "ratty_layout_cursor_escape"]
    pub safe fn cursor_escape(enabled: u16) -> u16;
    #[link_name = "ratty_layout_capability_length"]
    pub safe fn capability_length(length: u64) -> bool;
    #[link_name = "ratty_layout_osc_terminator"]
    pub safe fn osc_terminator(code: u16) -> bool;
    #[link_name = "ratty_layout_simple_physical"]
    pub safe fn simple_physical(code: u16) -> bool;
    #[link_name = "ratty_layout_system_physical"]
    pub safe fn system_physical(code: u16) -> bool;
    #[link_name = "ratty_layout_operator_physical"]
    pub safe fn operator_physical(code: u16) -> bool;
    #[link_name = "ratty_layout_navigation_physical"]
    pub safe fn navigation_physical(code: u16) -> bool;
    #[link_name = "ratty_layout_modifier_physical"]
    pub safe fn modifier_physical(code: u16) -> bool;
    #[link_name = "ratty_layout_frame_number"]
    pub safe fn frame_number(number: u64, count: u64) -> bool;
    #[link_name = "ratty_layout_compose_extent"]
    pub safe fn compose_extent(requested: u32, full: u32) -> u32;
    #[link_name = "ratty_layout_animation_running"]
    pub safe fn animation_running(state: u64, count: u64) -> bool;
    #[link_name = "ratty_layout_implicit_placement"]
    pub safe fn implicit_placement(fields: u64, named: u64) -> bool;
    #[link_name = "ratty_layout_parent_cycle"]
    pub safe fn parent_cycle(image: u32, ancestor: u32, named: u32, other: u32) -> bool;
    #[link_name = "ratty_layout_delete_layer"]
    pub safe fn delete_layer(mode: u32, actual: u32, target: u32) -> bool;
    #[link_name = "ratty_layout_external_medium"]
    pub safe fn external_medium(kind: u32, action: u32, medium: u32) -> bool;
    #[link_name = "ratty_layout_recheck_pins"]
    pub safe fn recheck_pins(before: u64, after: u64, pending: u64) -> bool;
    #[link_name = "ratty_layout_bulk_growth"]
    pub safe fn bulk_growth(old: u64, rows: u64) -> bool;
    #[link_name = "ratty_layout_scroll_count"]
    pub safe fn scroll_count(count: u16, bottom: u16) -> u16;
    #[link_name = "ratty_layout_anchors_fit"]
    pub safe fn anchors_fit(active: u16, saved: u16, cols: u16) -> bool;
    #[link_name = "ratty_layout_reusable_rows"]
    pub safe fn reusable_rows(old: u64, retained: u64, free: u64) -> u64;
    #[link_name = "ratty_layout_stack_depth"]
    pub safe fn stack_depth(depth: u64) -> bool;
    #[link_name = "ratty_layout_numeric_suffix"]
    pub safe fn numeric_suffix(code: u32) -> bool;
    #[link_name = "ratty_layout_source_area"]
    pub safe fn source_area(width: u32, height: u32) -> bool;
    #[link_name = "ratty_layout_clipped_anchor"]
    pub safe fn clipped_anchor(absolute: u64, first: u64) -> bool;
    #[link_name = "ratty_layout_steady_column"]
    pub safe fn steady_column(column: u16, cols: u16, pending: u16) -> bool;
    #[link_name = "ratty_layout_trim_outside"]
    pub safe fn trim_outside(old: u64, cols: u64, last: u64, rows: u64) -> bool;
    #[link_name = "ratty_layout_complete_height"]
    pub safe fn complete_height(old: u64, rows: u64, last: u64) -> bool;
    #[link_name = "ratty_layout_spare_reset"]
    pub safe fn spare_reset(trimmed: u64, styles: u64, expanded: u64) -> bool;
    #[link_name = "ratty_layout_vertical_zoom"]
    pub safe fn vertical_zoom(destination: u32, source: u32) -> bool;
    #[link_name = "ratty_layout_first_deadline"]
    pub safe fn first_deadline(prior: u32, next: u32) -> u32;
    #[link_name = "ratty_layout_event_suffix"]
    pub safe fn event_suffix(enabled: u16, action: u16) -> bool;
    #[link_name = "ratty_layout_empty_modifier"]
    pub safe fn empty_modifier(reported: u16, modifier: u16) -> bool;
    #[link_name = "ratty_layout_height_ceiling"]
    pub safe fn height_ceiling(capacity: u32, limit: u32) -> u32;
    #[link_name = "ratty_layout_tight_row"]
    pub safe fn tight_row(capacity: u64, length: u64) -> bool;
    #[link_name = "ratty_layout_reconcile_spares"]
    pub safe fn reconcile_spares(kept: u64, old: u64, spare: u64) -> bool;
    #[link_name = "ratty_layout_retain_history"]
    pub safe fn retain_history(moved: u64, limit: u64) -> bool;
    #[link_name = "ratty_layout_loop_setting"]
    pub safe fn loop_setting(prior: u32, requested: u32) -> u32;
    #[link_name = "ratty_layout_removable_frame"]
    pub safe fn removable_frame(count: u64) -> bool;
    #[link_name = "ratty_layout_shifted_alternate"]
    pub safe fn shifted_alternate(typed: u32, code: u32, shift: u32) -> bool;
    #[link_name = "ratty_layout_modifier_field"]
    pub safe fn modifier_field(reported: u16, modifier: u16) -> bool;
    #[link_name = "ratty_layout_source_rows"]
    pub safe fn source_rows(old: u32, rows: u32, used: u32) -> u32;
    #[link_name = "ratty_layout_saved_blank"]
    pub safe fn saved_blank(column: u32, available: u32) -> u32;
    #[link_name = "ratty_layout_reflow_offset"]
    pub safe fn reflow_offset(offset: u32, cols: u32) -> u32;
    #[link_name = "ratty_layout_pin_in_blanks"]
    pub safe fn pin_in_blanks(column: u64, content: u64) -> bool;
    #[link_name = "ratty_layout_legacy_spacing"]
    pub safe fn legacy_spacing(enabled: u16, zero: u16) -> bool;
    #[link_name = "ratty_layout_cell_append"]
    pub safe fn cell_append(used: u64, extra: u64) -> bool;
    #[link_name = "ratty_layout_text_selector"]
    pub safe fn text_selector(wide: u32, scalar: u32) -> bool;
    #[link_name = "ratty_layout_edit_fits"]
    pub safe fn edit_fits(pending: u64, length: u64, free: u64) -> bool;
    #[link_name = "ratty_layout_growth_origin"]
    pub safe fn growth_origin(history: u32, old: u32, rows: u32) -> u32;
    #[link_name = "ratty_layout_shrink_count"]
    pub safe fn shrink_count(old: u32, rows: u32) -> u32;
    #[link_name = "ratty_layout_direct_wrap"]
    pub safe fn direct_wrap(pending: u32, column: u32, cols: u32) -> bool;
    #[link_name = "ratty_layout_compact_spare"]
    pub safe fn compact_spare(styles: u64, expanded: u64) -> bool;
    #[link_name = "ratty_layout_reflow_height"]
    pub safe fn reflow_height(old: u32, rows: u32, narrow: u32) -> u32;
    #[link_name = "ratty_layout_retained_line"]
    pub safe fn retained_line(content: u64, cols: u64) -> bool;
    #[link_name = "ratty_layout_unchanged_layers"]
    pub safe fn unchanged_layers(prefix: u64, previous: u64, added: u64) -> bool;
    #[link_name = "ratty_layout_paired_layer"]
    pub safe fn paired_layer(before: u64, after: u64, index: u64) -> bool;
    #[link_name = "ratty_layout_trim_floor"]
    pub safe fn trim_floor(rows: u16, cursor: u16) -> u32;
    #[link_name = "ratty_layout_next_placement"]
    pub safe fn next_placement(current: u32) -> u32;
    #[link_name = "ratty_layout_placement_rank"]
    pub safe fn placement_rank(named: u32, internal: u32) -> u64;
    #[link_name = "ratty_layout_placement_offset"]
    pub safe fn placement_offset(requested: u32, cell: u32) -> u32;
    #[link_name = "ratty_layout_select_frame"]
    pub safe fn select_frame(current: u32, requested: u32, count: u32) -> u32;
    #[link_name = "ratty_layout_restart_clock"]
    pub safe fn restart_clock(current: u32, requested: u32) -> bool;
    #[link_name = "ratty_layout_frame_delay"]
    pub safe fn frame_delay(gap: u32, elapsed: u32) -> u32;
}
