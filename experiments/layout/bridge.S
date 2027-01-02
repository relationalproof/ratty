// Only height_pull borrows memory. All functions return a scalar.
// Validate nonempty dimensions before entering the constrained Rattle code.
.text
#ifdef __aarch64__
.macro ENTRY name
.p2align 2
.globl _ratty_layout_\name
_ratty_layout_\name:
.endm
#define BODY(name) .incbin name
#define NULL_HISTORY cbz x0, 9f
#define FIRST cbz w0, 9f
#define SECOND cbz w1, 9f
#define THIRD cbz x2, 9f
#define EMPTY mov x0, #0
// Darwin treats a semicolon as the start of a comment. Keep each
// instruction on its own line so the assembler emits every guard.
.macro WIDE
uxth w9, w0
uxth w10, w1
add w9, w9, #1
cmp w9, w10
b.hs 9f
.endm
.macro ORIGIN
cmp x0, x1
b.hs 9f
.endm
.macro FRAME
cmp w0, w1
b.hs 9f
cmp w2, #0
cset w2, ne
.endm
#else
// Rattle's baseline calling convention uses RDI, RSI, RDX, and RCX.
// R15 holds the stack limit. Each frame fits in one page.
#ifdef _WIN32
#define ENTER pushq %rdi ; pushq %rsi ; movq %rcx, %rdi ; movq %rdx, %rsi ; movq %r8, %rdx ; movq %r9, %rcx
#define LEAVE popq %rsi ; popq %rdi
#else
#define ENTER
#define LEAVE
#endif
.macro ENTRY name
.p2align 4
.globl ratty_layout_\name
ratty_layout_\name:
ENTER
.endm
#define BODY(name) pushq %r15 ; leaq -2048(%rsp), %r15 ; call 8f ; popq %r15 ; LEAVE ; ret ; 8: .incbin name
#define NULL_HISTORY testq %rdi, %rdi ; jz 9f
#define FIRST testw %di, %di ; jz 9f
#define SECOND testw %si, %si ; jz 9f
#define THIRD testq %rdx, %rdx ; jz 9f
#define EMPTY LEAVE ; xorl %eax, %eax
#define WIDE movzwl %di, %eax ; incl %eax ; movzwl %si, %r10d ; cmpl %r10d, %eax ; jae 9f
#define ORIGIN cmpq %rsi, %rdi ; jae 9f
#define FRAME cmpl %esi, %edi ; jae 9f ; testb %dl, %dl ; setne %dl
#endif

ENTRY clamp_cursor
SECOND
BODY("clamp_cursor.bin")

ENTRY reflow_span
FIRST
SECOND
BODY("reflow_span.bin")

ENTRY resize_row
THIRD
BODY("resize_row.bin")

ENTRY image_budget
BODY("image_budget.bin")

ENTRY clipped_span
BODY("clipped_span.bin")

ENTRY history_limit
BODY("history_limit.bin")

ENTRY height_pull
NULL_HISTORY
BODY("height_pull.bin")

ENTRY report_cell
SECOND
BODY("report_cell.bin")

ENTRY wide_tail
WIDE
BODY("wide_tail.bin")

ENTRY advance_origin
ORIGIN
BODY("advance_origin.bin")

ENTRY source_span
#ifdef __aarch64__
cbz w1, 9f
#else
testl %esi, %esi
jz 9f
#endif
BODY("source_span.bin")

ENTRY next_frame
FRAME
BODY("next_frame.bin")

ENTRY can_append_damage
BODY("can_append_damage.bin")

ENTRY erase_start
#ifdef __aarch64__
cmp w1, #0
cset w1, ne
#else
testb %sil, %sil
setne %sil
#endif
BODY("erase_start.bin")

ENTRY erase_end
#ifdef __aarch64__
cmp w2, #0
cset w2, ne
#else
testb %dl, %dl
setne %dl
#endif
BODY("erase_end.bin")

ENTRY reflow_extent
BODY("reflow_extent.bin")

ENTRY frame_delay
BODY("frame_delay.bin")

ENTRY complete_loop
BODY("complete_loop.bin")

ENTRY loops_exhausted
BODY("loops_exhausted.bin")

ENTRY frame_elapsed
BODY("frame_elapsed.bin")

ENTRY placement_offset
BODY("placement_offset.bin")

ENTRY select_frame
BODY("select_frame.bin")

ENTRY restart_clock
BODY("restart_clock.bin")

ENTRY next_placement
BODY("next_placement.bin")

ENTRY height_boundary
BODY("height_boundary.bin")

ENTRY spare_slots
BODY("spare_slots.bin")

ENTRY reflow_advance
BODY("reflow_advance.bin")

ENTRY damage_span
BODY("damage_span.bin")

ENTRY placement_end
BODY("placement_end.bin")

ENTRY reflow_top
BODY("reflow_top.bin")

ENTRY reflow_skip
BODY("reflow_skip.bin")

ENTRY damage_shift
BODY("damage_shift.bin")

ENTRY snapshot_supported
BODY("snapshot_supported.bin")

ENTRY snapshot_fits
BODY("snapshot_fits.bin")

ENTRY history_fits
BODY("history_fits.bin")

ENTRY pool_reuse
BODY("pool_reuse.bin")

ENTRY reflow_capacity
BODY("reflow_capacity.bin")

ENTRY reflow_floor
BODY("reflow_floor.bin")

ENTRY snapshot_limit
BODY("snapshot_limit.bin")

ENTRY snapshot_margins
BODY("snapshot_margins.bin")

ENTRY snapshot_frame
BODY("snapshot_frame.bin")

ENTRY queue_fits
BODY("queue_fits.bin")

ENTRY repeat_source
BODY("repeat_source.bin")

ENTRY restore_wrap
BODY("restore_wrap.bin")

ENTRY triple_scalar
BODY("triple_scalar.bin")

ENTRY hangul_index
BODY("hangul_index.bin")

ENTRY repeat_scalar
BODY("repeat_scalar.bin")

ENTRY snapshot_field
BODY("snapshot_field.bin")

ENTRY snapshot_footer
BODY("snapshot_footer.bin")

ENTRY snapshot_columns
BODY("snapshot_columns.bin")

ENTRY snapshot_style
BODY("snapshot_style.bin")

ENTRY reflow_free
BODY("reflow_free.bin")

ENTRY reflow_inline
BODY("reflow_inline.bin")

ENTRY reflow_target
BODY("reflow_target.bin")

ENTRY legacy_mouse
BODY("legacy_mouse.bin")

ENTRY mouse_offset
BODY("mouse_offset.bin")

ENTRY mouse_button
BODY("mouse_button.bin")

ENTRY frame_insert
BODY("frame_insert.bin")

ENTRY frame_delete
BODY("frame_delete.bin")

ENTRY frame_inside
BODY("frame_inside.bin")

ENTRY frame_overlap
BODY("frame_overlap.bin")

ENTRY frame_gap
BODY("frame_gap.bin")

ENTRY next_nonzero
BODY("next_nonzero.bin")

ENTRY automatic_start
BODY("automatic_start.bin")

ENTRY image_lines
BODY("image_lines.bin")

ENTRY frame_storage
BODY("frame_storage.bin")

ENTRY selection_columns
BODY("selection_columns.bin")

ENTRY selection_step
BODY("selection_step.bin")

ENTRY playback_state
BODY("playback_state.bin")

ENTRY keyboard_mask
BODY("keyboard_mask.bin")

ENTRY physical_ascii
BODY("physical_ascii.bin")

ENTRY keypad_digit
BODY("keypad_digit.bin")

ENTRY kitty_number
BODY("kitty_number.bin")

ENTRY control_digit
BODY("control_digit.bin")

ENTRY kitty_alternate
BODY("kitty_alternate.bin")

ENTRY tracking_mode
BODY("tracking_mode.bin")

ENTRY mouse_format
BODY("mouse_format.bin")

ENTRY cursor_shape
BODY("cursor_shape.bin")

ENTRY snapshot_body
BODY("snapshot_body.bin")

ENTRY image_limit
BODY("image_limit.bin")

ENTRY report_axis
BODY("report_axis.bin")

ENTRY move_up
BODY("move_up.bin")

ENTRY move_forward
BODY("move_forward.bin")

ENTRY origin_position
BODY("origin_position.bin")

ENTRY left_step
BODY("left_step.bin")

ENTRY margin_pair
BODY("margin_pair.bin")

ENTRY inside_margin
BODY("inside_margin.bin")

ENTRY edit_end
BODY("edit_end.bin")

ENTRY down_limit
BODY("down_limit.bin")

ENTRY bitmap_shape
BODY("bitmap_shape.bin")

ENTRY bitmap_budget
BODY("bitmap_budget.bin")

ENTRY raw_channels
BODY("raw_channels.bin")

ENTRY cell_metric
BODY("cell_metric.bin")

ENTRY crop_offset
BODY("crop_offset.bin")

ENTRY png_chunk
BODY("png_chunk.bin")

ENTRY png_methods
BODY("png_methods.bin")

ENTRY png_palette
BODY("png_palette.bin")

ENTRY png_pass
BODY("png_pass.bin")

ENTRY png_components
BODY("png_components.bin")

ENTRY png_alpha
BODY("png_alpha.bin")

ENTRY sixel_color
BODY("sixel_color.bin")

ENTRY sixel_values
BODY("sixel_values.bin")

ENTRY sixel_repeat
BODY("sixel_repeat.bin")

ENTRY sixel_aspect
BODY("sixel_aspect.bin")

ENTRY sixel_run
BODY("sixel_run.bin")

ENTRY sixel_dots
BODY("sixel_dots.bin")

ENTRY kitty_format
BODY("kitty_format.bin")

ENTRY image_eviction
BODY("image_eviction.bin")

ENTRY transfer_slice
BODY("transfer_slice.bin")

ENTRY command_key
BODY("command_key.bin")

ENTRY signed_key
BODY("signed_key.bin")

ENTRY literal_key
BODY("literal_key.bin")

ENTRY bank_images
BODY("bank_images.bin")

ENTRY bank_placements
BODY("bank_placements.bin")

ENTRY automatic_parent
BODY("automatic_parent.bin")

ENTRY parent_key
BODY("parent_key.bin")

ENTRY compact_cell
BODY("compact_cell.bin")

ENTRY padding_column
BODY("padding_column.bin")

ENTRY semantic_anchor
BODY("semantic_anchor.bin")

ENTRY dedicated_mode
BODY("dedicated_mode.bin")

ENTRY sgr_group
BODY("sgr_group.bin")

ENTRY underline_variant
BODY("underline_variant.bin")

ENTRY indexed_color
BODY("indexed_color.bin")

ENTRY rgb_color
BODY("rgb_color.bin")

ENTRY ansi_palette
BODY("ansi_palette.bin")

ENTRY transfer_budget
BODY("transfer_budget.bin")

ENTRY transfer_kind
BODY("transfer_kind.bin")

ENTRY animation_action
BODY("animation_action.bin")

ENTRY image_ids
BODY("image_ids.bin")

ENTRY keypad_suffix
BODY("keypad_suffix.bin")

ENTRY function_suffix
BODY("function_suffix.bin")

ENTRY simple_key
BODY("simple_key.bin")

ENTRY control_null
BODY("control_null.bin")

ENTRY control_delete
BODY("control_delete.bin")

ENTRY control_letter
BODY("control_letter.bin")

ENTRY kitty_operator
BODY("kitty_operator.bin")

ENTRY kitty_modifier
BODY("kitty_modifier.bin")

ENTRY mouse_sgr
BODY("mouse_sgr.bin")

ENTRY x10_button
BODY("x10_button.bin")

ENTRY pixel_divisor
BODY("pixel_divisor.bin")

ENTRY paste_newline
BODY("paste_newline.bin")

ENTRY zero_edit
BODY("zero_edit.bin")

ENTRY clipboard_selector
BODY("clipboard_selector.bin")

ENTRY clipboard_packet
BODY("clipboard_packet.bin")

ENTRY mime_length
BODY("mime_length.bin")

ENTRY grant_length
BODY("grant_length.bin")

ENTRY clipboard_slot
BODY("clipboard_slot.bin")

ENTRY clipboard_limit
BODY("clipboard_limit.bin")

ENTRY listing_space
BODY("listing_space.bin")

ENTRY ansi_mode
BODY("ansi_mode.bin")

ENTRY fixed_reset
BODY("fixed_reset.bin")

ENTRY private_default
BODY("private_default.bin")

ENTRY tracking_selector
BODY("tracking_selector.bin")

ENTRY format_selector
BODY("format_selector.bin")

ENTRY single_count
BODY("single_count.bin")

ENTRY pair_command
BODY("pair_command.bin")

ENTRY relative_zero
BODY("relative_zero.bin")

ENTRY pair_parameters
BODY("pair_parameters.bin")

ENTRY snapshot_base
BODY("snapshot_base.bin")

ENTRY primary_digit
BODY("primary_digit.bin")

ENTRY control_unit
BODY("control_unit.bin")

ENTRY control_literal
BODY("control_literal.bin")

ENTRY control_mask
BODY("control_mask.bin")

ENTRY pad_byte
BODY("pad_byte.bin")

ENTRY pad_suffix
BODY("pad_suffix.bin")

ENTRY cursor_suffix
BODY("cursor_suffix.bin")

ENTRY tilde_number
BODY("tilde_number.bin")

ENTRY kitty_system
BODY("kitty_system.bin")

ENTRY kitty_navigation
BODY("kitty_navigation.bin")

ENTRY kitty_lock
BODY("kitty_lock.bin")

ENTRY legacy_byte
BODY("legacy_byte.bin")

ENTRY punctuation_key
BODY("punctuation_key.bin")

ENTRY backspace_mods
BODY("backspace_mods.bin")

ENTRY kitty_unshifted
BODY("kitty_unshifted.bin")

ENTRY prompt_break
BODY("prompt_break.bin")

ENTRY prompt_start
BODY("prompt_start.bin")

ENTRY prompt_input
BODY("prompt_input.bin")

ENTRY prompt_output
BODY("prompt_output.bin")

ENTRY sgr_set
BODY("sgr_set.bin")

ENTRY sgr_clear
BODY("sgr_clear.bin")

ENTRY sgr_foreground
BODY("sgr_foreground.bin")

ENTRY sgr_background
BODY("sgr_background.bin")

ENTRY sgr_extended
BODY("sgr_extended.bin")

ENTRY palette_offset
BODY("palette_offset.bin")

ENTRY indexed_fields
BODY("indexed_fields.bin")

ENTRY rgb_fields
BODY("rgb_fields.bin")

ENTRY hex_digit
BODY("hex_digit.bin")

ENTRY status_length
BODY("status_length.bin")

ENTRY sixel_parameter
BODY("sixel_parameter.bin")

ENTRY sixel_row
BODY("sixel_row.bin")

ENTRY sixel_opaque
BODY("sixel_opaque.bin")

ENTRY named_image
BODY("named_image.bin")

ENTRY kitty_reply
BODY("kitty_reply.bin")

ENTRY reply_frame
BODY("reply_frame.bin")

ENTRY raw_dimensions
BODY("raw_dimensions.bin")

ENTRY inflated_length
BODY("inflated_length.bin")

ENTRY raw_frame
BODY("raw_frame.bin")

ENTRY bitmap_action
BODY("bitmap_action.bin")

ENTRY image_range
BODY("image_range.bin")

ENTRY height_growth
BODY("height_growth.bin")

ENTRY height_shrink
BODY("height_shrink.bin")

ENTRY bottom_anchor
BODY("bottom_anchor.bin")

ENTRY margin_end
BODY("margin_end.bin")

ENTRY mode_state
BODY("mode_state.bin")

ENTRY vertical_up
BODY("vertical_up.bin")

ENTRY vertical_down
BODY("vertical_down.bin")

ENTRY absolute_row
BODY("absolute_row.bin")

ENTRY edit_cells
BODY("edit_cells.bin")

ENTRY edit_lines
BODY("edit_lines.bin")

ENTRY erase_request
BODY("erase_request.bin")

ENTRY paste_space
BODY("paste_space.bin")

ENTRY mouse_index
BODY("mouse_index.bin")

ENTRY legacy_function
BODY("legacy_function.bin")

ENTRY shift_scalar
BODY("shift_scalar.bin")

ENTRY kitty_numeric
BODY("kitty_numeric.bin")

ENTRY kitty_function
BODY("kitty_function.bin")

ENTRY physical_alnum
BODY("physical_alnum.bin")

ENTRY base64_padding
BODY("base64_padding.bin")

ENTRY alias_length
BODY("alias_length.bin")

ENTRY delete_named
BODY("delete_named.bin")

ENTRY delete_position
BODY("delete_position.bin")

ENTRY placement_matches
BODY("placement_matches.bin")

ENTRY delete_last_frame
BODY("delete_last_frame.bin")

ENTRY replace_by_id
BODY("replace_by_id.bin")

ENTRY one_more_row
BODY("one_more_row.bin")

ENTRY full_region
BODY("full_region.bin")

ENTRY whole_row
BODY("whole_row.bin")

ENTRY horizontal_forward
BODY("horizontal_forward.bin")

ENTRY absolute_column
BODY("absolute_column.bin")

ENTRY tab_command
BODY("tab_command.bin")

ENTRY mode_burst
BODY("mode_burst.bin")

ENTRY dcs_interruption
BODY("dcs_interruption.bin")

ENTRY alternate_mode
BODY("alternate_mode.bin")

ENTRY cursor_escape
BODY("cursor_escape.bin")

ENTRY capability_length
BODY("capability_length.bin")

ENTRY osc_terminator
BODY("osc_terminator.bin")

ENTRY simple_physical
BODY("simple_physical.bin")

ENTRY system_physical
BODY("system_physical.bin")

ENTRY operator_physical
BODY("operator_physical.bin")

ENTRY navigation_physical
BODY("navigation_physical.bin")

ENTRY modifier_physical
BODY("modifier_physical.bin")

ENTRY frame_number
BODY("frame_number.bin")

ENTRY compose_extent
BODY("compose_extent.bin")

ENTRY animation_running
BODY("animation_running.bin")

ENTRY implicit_placement
BODY("implicit_placement.bin")

ENTRY parent_cycle
BODY("parent_cycle.bin")

ENTRY delete_layer
BODY("delete_layer.bin")

ENTRY external_medium
BODY("external_medium.bin")

ENTRY recheck_pins
BODY("recheck_pins.bin")

ENTRY bulk_growth
BODY("bulk_growth.bin")

ENTRY scroll_count
BODY("scroll_count.bin")

ENTRY anchors_fit
BODY("anchors_fit.bin")

ENTRY reusable_rows
BODY("reusable_rows.bin")

ENTRY stack_depth
BODY("stack_depth.bin")

ENTRY numeric_suffix
BODY("numeric_suffix.bin")

ENTRY source_area
BODY("source_area.bin")

ENTRY clipped_anchor
BODY("clipped_anchor.bin")

ENTRY steady_column
BODY("steady_column.bin")

ENTRY trim_outside
BODY("trim_outside.bin")

ENTRY complete_height
BODY("complete_height.bin")

ENTRY spare_reset
BODY("spare_reset.bin")

ENTRY vertical_zoom
BODY("vertical_zoom.bin")

ENTRY first_deadline
BODY("first_deadline.bin")

ENTRY event_suffix
BODY("event_suffix.bin")

ENTRY empty_modifier
BODY("empty_modifier.bin")

ENTRY height_ceiling
BODY("height_ceiling.bin")

ENTRY tight_row
BODY("tight_row.bin")

ENTRY reconcile_spares
BODY("reconcile_spares.bin")

ENTRY retain_history
BODY("retain_history.bin")

ENTRY loop_setting
BODY("loop_setting.bin")

ENTRY removable_frame
BODY("removable_frame.bin")

ENTRY shifted_alternate
BODY("shifted_alternate.bin")

ENTRY modifier_field
BODY("modifier_field.bin")

ENTRY source_rows
BODY("source_rows.bin")

ENTRY saved_blank
BODY("saved_blank.bin")

ENTRY reflow_offset
BODY("reflow_offset.bin")

ENTRY pin_in_blanks
BODY("pin_in_blanks.bin")

ENTRY legacy_spacing
BODY("legacy_spacing.bin")

ENTRY cell_append
BODY("cell_append.bin")

ENTRY text_selector
BODY("text_selector.bin")

ENTRY edit_fits
BODY("edit_fits.bin")

ENTRY growth_origin
BODY("growth_origin.bin")

ENTRY shrink_count
BODY("shrink_count.bin")

ENTRY direct_wrap
BODY("direct_wrap.bin")

ENTRY compact_spare
BODY("compact_spare.bin")

ENTRY reflow_height
BODY("reflow_height.bin")

ENTRY retained_line
BODY("retained_line.bin")

ENTRY unchanged_layers
BODY("unchanged_layers.bin")

ENTRY paired_layer
BODY("paired_layer.bin")

ENTRY trim_floor
BODY("trim_floor.bin")

ENTRY placement_rank
BODY("placement_rank.bin")

9:
EMPTY
ret
