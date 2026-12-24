#ifndef RATTY_LAYOUT_H
#define RATTY_LAYOUT_H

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

#ifdef __cplusplus
}
#endif

#endif
