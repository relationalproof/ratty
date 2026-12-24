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
  return 0;
}
