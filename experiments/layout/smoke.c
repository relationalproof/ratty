// Compile and link this consumer against the matching target library.
#include "ratty_layout.h"
#include <assert.h>

int main(void) {
  assert(ratty_layout_clamp_cursor(79, 40) == 39);
  assert(ratty_layout_clamp_cursor(1, 0) == 0);
  assert(ratty_layout_reflow_span(2, 1) == 1);
  assert(ratty_layout_resize_row(UINT64_MAX, 0, 3) == 2);
  assert(ratty_layout_image_budget(UINT64_MAX, 1) == UINT64_MAX - 1);
  assert(ratty_layout_clipped_span(3, UINT32_MAX, 8) == 5);
  uint64_t rows = ratty_layout_history_limit(3, 16);
  assert(rows == 16);
  assert(ratty_layout_height_pull(&rows, 7, 0) == 0 && rows == 16);
  assert(ratty_layout_height_pull(&rows, 7, 1) == 7 && rows == 9);
  assert(ratty_layout_height_pull(&rows, UINT64_MAX, 255) == 9 && rows == 0);
  assert(ratty_layout_height_pull(0, 5, 1) == 0);
  assert(ratty_layout_report_cell(39, 40) == 40);
  assert(ratty_layout_wide_tail(0, 0) == 0);
  assert(ratty_layout_wide_tail(38, 40) == 39);
  assert(ratty_layout_wide_tail(UINT16_MAX, 40) == 0);
  assert(ratty_layout_advance_origin(0, 0) == 0);
  assert(ratty_layout_advance_origin(1, 3) == 2);
  assert(ratty_layout_advance_origin(UINT64_MAX, 3) == 0);
  assert(ratty_layout_source_span(0, 65536) == 65536);
  assert(ratty_layout_next_frame(0, 0, false) == 0);
  assert(ratty_layout_next_frame(1, 2, true) == 0);
  assert(ratty_layout_next_frame(1, 2, false) == 1);
  assert(ratty_layout_can_append_damage(63));
  assert(!ratty_layout_can_append_damage(64));
  assert(ratty_layout_erase_start(0, true) == 0);
  assert(ratty_layout_erase_start(7, true) == 6);
  assert(ratty_layout_erase_end(7, 8, true) == 8);
  assert(ratty_layout_erase_end(UINT16_MAX, UINT16_MAX, true) == UINT16_MAX);
  assert(ratty_layout_reflow_extent(3, 5, 7) == 7);
  assert(ratty_layout_complete_loop(UINT32_MAX) == UINT32_MAX);
  assert(!ratty_layout_loops_exhausted(UINT32_MAX, 0));
  assert(ratty_layout_loops_exhausted(3, 3));
  assert(ratty_layout_height_boundary(UINT32_MAX, UINT32_MAX, 0) == UINT64_C(8589934590));
  assert(ratty_layout_height_boundary(3, 4, 8) == 3);
  assert(ratty_layout_spare_slots(1000, 780, 15) == 205);
  assert(ratty_layout_spare_slots(UINT64_MAX, 2, UINT64_MAX) == 0);
  assert(ratty_layout_reflow_advance(65530, 12, UINT16_MAX) == UINT16_MAX);
  assert(ratty_layout_reflow_advance(3, 4, 8) == 7);
  assert(ratty_layout_damage_span(65, 64) == 1);
  assert(ratty_layout_damage_span(64, 64) == 0);
  assert(ratty_layout_placement_end(UINT32_MAX, 1) == UINT32_MAX);
  assert(ratty_layout_placement_end(7, 4) == 11);
  assert(ratty_layout_trim_floor(1, UINT16_MAX) == 65536);
  assert(ratty_layout_trim_floor(19, 0) == 19);
  assert(ratty_layout_next_placement(UINT32_MAX) == 0);
  assert(ratty_layout_placement_rank(0, UINT32_MAX) == UINT64_C(8589934591));
  assert(ratty_layout_placement_rank(UINT32_MAX, 0) < ratty_layout_placement_rank(0, 0));
  assert(ratty_layout_placement_offset(UINT32_MAX, 8) == 7);
  assert(ratty_layout_select_frame(1, 3, 3) == 2);
  assert(ratty_layout_select_frame(1, 4, 3) == 1);
  assert(ratty_layout_restart_clock(1, 3));
  assert(!ratty_layout_restart_clock(2, 3));
  assert(ratty_layout_frame_elapsed(10, UINT32_MAX) == UINT32_MAX);
  assert(ratty_layout_frame_delay(30, 7) == 23);
  assert(ratty_layout_frame_delay(0, UINT32_MAX) == 0);
  return 0;
}
