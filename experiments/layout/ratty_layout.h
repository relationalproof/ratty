#ifndef RATTY_LAYOUT_H
#define RATTY_LAYOUT_H

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

// Experimental layout exports independent of the terminal handle ABI.
// An empty grid or an empty span returns zero.
uint16_t ratty_layout_clamp_cursor(uint16_t index, uint16_t columns);
uint16_t ratty_layout_reflow_span(uint16_t remaining, uint16_t free_columns);
uint64_t ratty_layout_resize_row(uint64_t absolute, uint64_t first, uint64_t rows);
uint64_t ratty_layout_image_budget(uint64_t limit, uint64_t used);
uint32_t ratty_layout_clipped_span(uint32_t start, uint32_t length, uint32_t extent);

uint64_t ratty_layout_history_limit(uint64_t lines, uint64_t page);
// Pass a writable, aligned counter. A nonzero bottom flag enables pulling.
// Subtract the returned number of rows from *history. NULL returns zero.
uint64_t ratty_layout_height_pull(uint64_t *history, uint64_t growth, uint8_t bottom);

// Report one-based pointer cells. Invalid dimensions or indices for the
// wide tail, circular origin, and animation frame helpers return zero.
uint16_t ratty_layout_report_cell(uint16_t index, uint16_t count);
uint16_t ratty_layout_wide_tail(uint16_t head, uint16_t columns);
uint64_t ratty_layout_advance_origin(uint64_t first, uint64_t rows);
uint32_t ratty_layout_source_span(uint32_t requested, uint32_t available);
uint32_t ratty_layout_next_frame(uint32_t current, uint32_t count, bool repeat);
bool ratty_layout_can_append_damage(uint64_t used);

// Erase spans use an exclusive end. Cursor extents use one-based columns.
uint16_t ratty_layout_erase_start(uint16_t start, bool tail);
uint16_t ratty_layout_erase_end(uint16_t end, uint16_t columns, bool head);
uint16_t ratty_layout_reflow_extent(uint16_t content, uint16_t active, uint16_t saved);
uint32_t ratty_layout_complete_loop(uint32_t completed);
bool ratty_layout_loops_exhausted(uint32_t completed, uint32_t limit);
uint32_t ratty_layout_frame_elapsed(uint32_t previous, uint32_t delta);
uint64_t ratty_layout_height_boundary(uint32_t history, uint32_t retained, uint32_t rows);
uint64_t ratty_layout_spare_slots(uint64_t limit, uint64_t history, uint64_t pooled);
uint16_t ratty_layout_reflow_advance(uint16_t offset, uint16_t count, uint16_t end);
uint16_t ratty_layout_damage_span(uint16_t rows, uint16_t base);
uint32_t ratty_layout_placement_end(uint32_t pixels, uint32_t offset);
uint64_t ratty_layout_reflow_top(uint64_t total, uint64_t height);
uint64_t ratty_layout_reflow_skip(uint64_t top, uint64_t first);
uint16_t ratty_layout_damage_shift(uint16_t bit);
bool ratty_layout_snapshot_supported(uint16_t version, uint16_t ceiling);
bool ratty_layout_snapshot_fits(uint64_t used, uint64_t payload, uint64_t limit);
bool ratty_layout_history_fits(uint64_t lines, uint64_t rows, uint64_t capacity);
uint64_t ratty_layout_pool_reuse(uint64_t ready, uint64_t present, uint64_t target);
uint64_t ratty_layout_reflow_capacity(uint64_t source, uint64_t history, uint64_t rows);
uint64_t ratty_layout_reflow_floor(uint64_t emitted, uint64_t height, uint64_t extent);
uint64_t ratty_layout_snapshot_limit(uint64_t requested);
bool ratty_layout_snapshot_margins(uint16_t top, uint16_t bottom, uint16_t rows);
bool ratty_layout_snapshot_frame(uint64_t index, uint64_t count);
bool ratty_layout_queue_fits(uint64_t used, uint64_t added);
uint32_t ratty_layout_repeat_source(uint16_t x, uint16_t pending);
bool ratty_layout_restore_wrap(uint16_t x, uint16_t cols, uint16_t pending);
bool ratty_layout_triple_scalar(uint32_t cp);
uint32_t ratty_layout_hangul_index(uint32_t cp);
bool ratty_layout_repeat_scalar(uint32_t cp);
bool ratty_layout_snapshot_field(uint64_t len, uint64_t limit, uint64_t unread);
bool ratty_layout_snapshot_footer(uint64_t body, uint64_t limit);
bool ratty_layout_snapshot_columns(uint16_t left, uint16_t right, uint16_t cols);
bool ratty_layout_snapshot_style(uint16_t flags, uint16_t underline);
uint16_t ratty_layout_reflow_free(uint16_t cols, uint16_t offset);
bool ratty_layout_reflow_inline(uint16_t offset, uint16_t extent, uint16_t cols);
uint64_t ratty_layout_reflow_target(uint32_t row, uint32_t spare);
bool ratty_layout_legacy_mouse(uint16_t col, uint16_t row);
uint32_t ratty_layout_mouse_offset(uint16_t value);
uint16_t ratty_layout_mouse_button(uint16_t n);
uint64_t ratty_layout_frame_insert(uint64_t n, uint64_t count);
uint64_t ratty_layout_frame_delete(uint64_t n, uint64_t count);
bool ratty_layout_frame_inside(uint32_t offset, uint32_t width, uint32_t bound);
bool ratty_layout_frame_overlap(uint32_t a, uint32_t b, uint32_t width);
uint32_t ratty_layout_frame_gap(uint32_t raw);
uint32_t ratty_layout_next_nonzero(uint32_t id);
uint32_t ratty_layout_automatic_start(uint32_t id);
uint32_t ratty_layout_image_lines(uint32_t rows, uint32_t wrap, uint32_t limit);
bool ratty_layout_frame_storage(uint64_t used, uint64_t bytes, uint64_t available);
bool ratty_layout_selection_columns(uint16_t a, uint16_t b, uint16_t cols);
uint64_t ratty_layout_selection_step(uint64_t index, uint64_t target);
bool ratty_layout_playback_state(uint32_t state);
bool ratty_layout_keyboard_mask(uint16_t flags);
uint16_t ratty_layout_physical_ascii(uint16_t key);
uint16_t ratty_layout_keypad_digit(uint16_t key);
uint16_t ratty_layout_kitty_number(uint16_t key);
uint16_t ratty_layout_control_digit(uint16_t byte);
bool ratty_layout_kitty_alternate(uint32_t code);
bool ratty_layout_tracking_mode(uint16_t mode);
bool ratty_layout_mouse_format(uint16_t mode);
bool ratty_layout_cursor_shape(uint16_t shape);
uint64_t ratty_layout_snapshot_body(uint64_t length);
bool ratty_layout_image_limit(uint64_t limit, uint64_t maximum);
uint32_t ratty_layout_report_axis(uint16_t at, uint16_t origin);
uint16_t ratty_layout_move_up(uint16_t row, uint16_t top, uint16_t count);
uint16_t ratty_layout_move_forward(uint16_t at, uint16_t count, uint16_t edge);
uint16_t ratty_layout_origin_position(uint16_t n, uint16_t origin, uint16_t edge);
uint16_t ratty_layout_left_step(uint16_t col, uint16_t home, uint16_t count);
bool ratty_layout_margin_pair(uint16_t first, uint16_t last, uint16_t size);
bool ratty_layout_inside_margin(uint16_t at, uint16_t low, uint16_t high);
uint32_t ratty_layout_edit_end(uint16_t start, uint16_t count, uint16_t edge);
uint16_t ratty_layout_down_limit(uint16_t row, uint16_t bottom, uint16_t edge);
bool ratty_layout_bitmap_shape(uint32_t width, uint32_t height);
bool ratty_layout_bitmap_budget(uint64_t bytes, uint64_t limit);
bool ratty_layout_raw_channels(uint16_t channels);
uint32_t ratty_layout_cell_metric(uint32_t pixels);
uint32_t ratty_layout_crop_offset(uint32_t offset, uint32_t extent);
bool ratty_layout_png_chunk(uint64_t length, uint64_t available);
bool ratty_layout_png_methods(uint16_t compression, uint16_t filter, uint16_t interlace);
bool ratty_layout_png_palette(uint64_t kind, uint64_t length);
uint32_t ratty_layout_png_pass(uint32_t extent, uint32_t start);
uint16_t ratty_layout_png_components(uint16_t kind, uint16_t depth);
bool ratty_layout_png_alpha(uint64_t kind, uint64_t length, uint64_t entries);
bool ratty_layout_sixel_color(uint32_t mode, uint32_t first);
bool ratty_layout_sixel_values(uint32_t second, uint32_t third);
uint32_t ratty_layout_sixel_repeat(uint32_t count);
uint32_t ratty_layout_sixel_aspect(uint32_t mode);
bool ratty_layout_sixel_run(uint64_t end, uint64_t steps);
uint16_t ratty_layout_sixel_dots(uint16_t byte);
uint32_t ratty_layout_kitty_format(uint32_t code);
bool ratty_layout_image_eviction(uint64_t total, uint64_t limit, uint64_t count);
bool ratty_layout_transfer_slice(uint64_t offset, uint64_t count, uint64_t available);
bool ratty_layout_command_key(uint16_t key);
bool ratty_layout_signed_key(uint16_t key);
bool ratty_layout_literal_key(uint64_t key, uint64_t length);
bool ratty_layout_bank_images(uint16_t count);
bool ratty_layout_bank_placements(uint64_t count);
bool ratty_layout_automatic_parent(uint32_t parent, uint32_t named);
bool ratty_layout_parent_key(uint32_t internal, uint32_t parent, uint32_t named);
bool ratty_layout_compact_cell(uint32_t kind, uint32_t scalar);
bool ratty_layout_padding_column(uint16_t x, uint16_t cols);
bool ratty_layout_semantic_anchor(uint16_t anchor);
bool ratty_layout_dedicated_mode(uint16_t mode);
bool ratty_layout_sgr_group(uint16_t code);
uint16_t ratty_layout_underline_variant(uint16_t variant);
bool ratty_layout_indexed_color(uint16_t index);
bool ratty_layout_rgb_color(uint16_t red, uint16_t green, uint16_t blue);
uint16_t ratty_layout_ansi_palette(uint16_t code);
bool ratty_layout_transfer_budget(uint64_t staged, uint64_t incoming);
uint16_t ratty_layout_transfer_kind(uint16_t action);
bool ratty_layout_animation_action(uint32_t action, uint32_t deletion);
bool ratty_layout_image_ids(uint32_t id, uint32_t number);
uint16_t ratty_layout_keypad_suffix(uint16_t key);
uint16_t ratty_layout_function_suffix(uint16_t key);
uint16_t ratty_layout_simple_key(uint16_t code);
bool ratty_layout_control_null(uint16_t code);
bool ratty_layout_control_delete(uint16_t code);
bool ratty_layout_control_letter(uint16_t code);
uint16_t ratty_layout_kitty_operator(uint16_t code);
uint16_t ratty_layout_kitty_modifier(uint16_t code);
bool ratty_layout_mouse_sgr(uint16_t code);
bool ratty_layout_x10_button(uint16_t button);
uint32_t ratty_layout_pixel_divisor(uint32_t pixels);
bool ratty_layout_paste_newline(uint16_t code);
bool ratty_layout_zero_edit(uint16_t code);
bool ratty_layout_clipboard_selector(uint64_t length);
bool ratty_layout_clipboard_packet(uint64_t length);
bool ratty_layout_mime_length(uint64_t length);
bool ratty_layout_grant_length(uint64_t length);
bool ratty_layout_clipboard_slot(uint64_t used);
uint64_t ratty_layout_clipboard_limit(uint64_t requested);
bool ratty_layout_listing_space(uint64_t used, uint64_t length);
bool ratty_layout_ansi_mode(uint16_t code);
bool ratty_layout_fixed_reset(uint16_t code);
bool ratty_layout_private_default(uint16_t code);
bool ratty_layout_tracking_selector(uint16_t code);
bool ratty_layout_format_selector(uint16_t code);
bool ratty_layout_single_count(uint16_t code);
bool ratty_layout_pair_command(uint16_t code);
bool ratty_layout_relative_zero(uint16_t code);
bool ratty_layout_pair_parameters(uint64_t separators, uint64_t trailing);
bool ratty_layout_snapshot_base(uint16_t version);
bool ratty_layout_primary_digit(uint16_t code);
bool ratty_layout_control_unit(uint16_t code);
bool ratty_layout_control_literal(uint16_t code);
bool ratty_layout_control_mask(uint16_t code);
uint16_t ratty_layout_pad_byte(uint16_t code);
uint16_t ratty_layout_pad_suffix(uint16_t code);
uint16_t ratty_layout_cursor_suffix(uint16_t code);
uint16_t ratty_layout_tilde_number(uint16_t code);
uint16_t ratty_layout_kitty_system(uint16_t code);
uint16_t ratty_layout_kitty_navigation(uint16_t code);
bool ratty_layout_kitty_lock(uint16_t code);
uint16_t ratty_layout_legacy_byte(uint16_t code);
uint16_t ratty_layout_punctuation_key(uint16_t code);
bool ratty_layout_backspace_mods(uint16_t code);
bool ratty_layout_kitty_unshifted(uint16_t code);
bool ratty_layout_prompt_break(uint16_t code);
bool ratty_layout_prompt_start(uint16_t code);
bool ratty_layout_prompt_input(uint16_t code);
bool ratty_layout_prompt_output(uint16_t code);
uint16_t ratty_layout_sgr_set(uint16_t code);
uint16_t ratty_layout_sgr_clear(uint16_t code);
bool ratty_layout_sgr_foreground(uint16_t code);
bool ratty_layout_sgr_background(uint16_t code);
bool ratty_layout_sgr_extended(uint16_t code);
uint16_t ratty_layout_palette_offset(uint16_t index);
bool ratty_layout_indexed_fields(uint64_t kind, uint64_t count);
bool ratty_layout_rgb_fields(uint64_t kind, uint64_t count);
uint16_t ratty_layout_hex_digit(uint16_t digit);
bool ratty_layout_status_length(uint64_t length);
bool ratty_layout_sixel_parameter(uint32_t value);
bool ratty_layout_sixel_row(uint32_t value);
bool ratty_layout_sixel_opaque(uint32_t background);
bool ratty_layout_named_image(uint32_t id, uint32_t number);
bool ratty_layout_kitty_reply(uint32_t quiet, uint32_t success);
bool ratty_layout_reply_frame(uint32_t action, uint32_t frame);
bool ratty_layout_raw_dimensions(uint32_t width, uint32_t height);
bool ratty_layout_inflated_length(uint64_t length);
bool ratty_layout_raw_frame(uint32_t format, uint32_t action);
bool ratty_layout_bitmap_action(uint16_t code);
bool ratty_layout_image_range(uint32_t id, uint32_t first, uint32_t last);
bool ratty_layout_height_growth(uint64_t old, uint64_t rows, uint64_t previous);
bool ratty_layout_height_shrink(uint64_t old, uint64_t rows, uint64_t free);
bool ratty_layout_bottom_anchor(uint32_t row, uint32_t height);
uint16_t ratty_layout_margin_end(uint16_t value, uint16_t size);
uint16_t ratty_layout_mode_state(uint16_t enabled);
bool ratty_layout_vertical_up(uint16_t code);
bool ratty_layout_vertical_down(uint16_t code);
bool ratty_layout_absolute_row(uint16_t code);
bool ratty_layout_edit_cells(uint16_t code);
bool ratty_layout_edit_lines(uint16_t code);
bool ratty_layout_erase_request(uint16_t op, uint16_t mode);
bool ratty_layout_paste_space(uint16_t code);
uint32_t ratty_layout_mouse_index(uint32_t value);
bool ratty_layout_legacy_function(uint16_t key, uint16_t mods);
bool ratty_layout_shift_scalar(uint32_t scalar);
bool ratty_layout_kitty_numeric(uint16_t code);
bool ratty_layout_kitty_function(uint16_t code);
bool ratty_layout_physical_alnum(uint16_t code);
bool ratty_layout_base64_padding(uint64_t padding, uint64_t residue);
bool ratty_layout_alias_length(uint64_t length);
bool ratty_layout_delete_named(uint16_t code);
bool ratty_layout_delete_position(uint16_t code);
bool ratty_layout_placement_matches(uint32_t wanted, uint32_t actual);
bool ratty_layout_delete_last_frame(uint64_t frames, uint64_t selector);
bool ratty_layout_replace_by_id(uint32_t kind, uint32_t number);
uint32_t ratty_layout_trim_floor(uint16_t rows, uint16_t cursor);
uint32_t ratty_layout_next_placement(uint32_t current);
uint64_t ratty_layout_placement_rank(uint32_t named, uint32_t internal);
uint32_t ratty_layout_placement_offset(uint32_t requested, uint32_t cell);
uint32_t ratty_layout_select_frame(uint32_t current, uint32_t requested, uint32_t count);
bool ratty_layout_restart_clock(uint32_t current, uint32_t requested);
uint32_t ratty_layout_frame_delay(uint32_t gap, uint32_t elapsed);

#ifdef __cplusplus
}
#endif

#endif
