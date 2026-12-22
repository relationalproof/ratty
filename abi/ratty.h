#ifndef RATTY_H
#define RATTY_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define RATTY_ABI_VERSION 1
#define RATTY_OK 0
#define RATTY_INVALID 1
#define RATTY_VERSION 2
#define RATTY_LIMIT 3
#define RATTY_RESIZE_REJECTED 4
#define RATTY_PANIC 5

typedef struct Ratty Ratty;
/* Borrowed until the next call on this handle. No trailing NUL. */
typedef struct {
    const uint8_t *data;
    size_t len;
} RattyBytes;

typedef struct {
    uint16_t cols, rows, x, y, snapshot_version;
    uint8_t visible, pending_wrap, alternate, keyboard_flags;
    uint32_t history;
    size_t images, placements, frames, decoded_bytes, pending_bytes;
} RattyState;

#define RATTY_BLANK 0
#define RATTY_SINGLE 1
#define RATTY_WIDE 2
#define RATTY_TAIL 3
#define RATTY_PADDING 4
#define RATTY_DEFAULT_COLOR 256
typedef struct {
    RattyBytes text;
    uint32_t fg, bg, underline_color;
    uint16_t flags;
    uint8_t kind, underline, wrapped;
} RattyCell;

uint32_t ratty_abi_version(void);
uint16_t ratty_v1_reader_version(void);
/* On failure constructors leave *out unchanged. Free a successful result once. */
int32_t ratty_v1_new(uint16_t cols, uint16_t rows, size_t history, Ratty **out);
int32_t ratty_v1_restore(const uint8_t *data, size_t len, Ratty **out);
void ratty_v1_free(Ratty *t);
int32_t ratty_v1_snapshot(Ratty *t, uint16_t reader, size_t limit, RattyBytes *out);
/* Inspect consumed even on success. Drain events before retrying the suffix. */
int32_t ratty_v1_feed(Ratty *t, const uint8_t *data, size_t len, size_t *consumed);
int32_t ratty_v1_resize(Ratty *t, uint16_t cols, uint16_t rows, uint32_t cell_w, uint32_t cell_h);
int32_t ratty_v1_state(Ratty *t, RattyState *out);
/* y is a zero-based viewport row. Negative rows address history, newest at -1. */
int32_t ratty_v1_cell(Ratty *t, uint16_t x, int32_t y, RattyCell *out);
int32_t ratty_v1_text(Ratty *t, RattyBytes *out);
int32_t ratty_v1_events(Ratty *t, RattyBytes *out);
int32_t ratty_v1_dirty_rows(Ratty *t, RattyBytes *out);
int32_t ratty_v1_focus(Ratty *t, uint8_t focused, RattyBytes *out);
int32_t ratty_v1_paste_check(Ratty *t, const uint8_t *data, size_t len, uint8_t *confirm);
int32_t ratty_v1_paste(Ratty *t, const uint8_t *data, size_t len, RattyBytes *out);
int32_t ratty_v1_key(Ratty *t, uint8_t key, uint8_t action, uint8_t mods, uint8_t consumed,
                     uint8_t composing, uint32_t unshifted, const uint8_t *text,
                     size_t len, RattyBytes *out);
int32_t ratty_v1_mouse(Ratty *t, uint8_t action, uint8_t button, uint8_t mods,
                       uint8_t held, int32_t x, int32_t y, RattyBytes *out);
int32_t ratty_v1_image_limit(Ratty *t, size_t bytes);
int32_t ratty_v1_tick(Ratty *t, uint32_t elapsed_ms, uint8_t *changed);
int32_t ratty_v1_paint(Ratty *t, uint32_t width, uint32_t height, RattyBytes *out);

/* The pixels and damage list share the normal per-handle borrow lifetime. */
typedef struct {
    uint32_t x, y, width, height;
} RattyRect;

typedef struct {
    RattyBytes pixels;
    const RattyRect *damage;
    size_t count;
    uint32_t stride;
} RattyFrame;

int32_t ratty_v1_repaint(Ratty *t, uint32_t width, uint32_t height,
                         int32_t min_z, int32_t max_z, RattyFrame *out);
int32_t ratty_v1_drop_surface(Ratty *t);

#ifdef __cplusplus
}
#endif
#endif
