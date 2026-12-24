// Map libghostty-vt's public API to the little-endian probe protocol.
#include <ghostty/vt.h>
#include <png.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define CHECK(call)                                                            \
  do {                                                                         \
    GhosttyResult rc = (call);                                                 \
    if (rc != GHOSTTY_SUCCESS) {                                               \
      fprintf(stderr, "%s failed (%d) at line %d\n", #call, (int)rc,           \
              __LINE__);                                                       \
      abort();                                                                 \
    }                                                                          \
  } while (0)

typedef struct {
  GhosttyTerminal t;
  GhosttyOscParser osc;
  GhosttySgrParser sgr;
  GhosttyTrackedGridRef anchors[2];
  GhosttyMouseEncoder mouse;
  GhosttyMouseEvent pointer;
  bool refresh_mouse;
  bool grid_cells;
  GhosttyRenderState frame;
  GhosttyRenderStateRowIterator rows;
  GhosttyRenderStateRowCells cells;
  void *out;
  GhosttySizeReportSize size;
} Probe;

extern void append_bytes(void *out, const uint8_t *data, size_t len);

static void byte(Probe *p, uint8_t b) { append_bytes(p->out, &b, 1); }
static void word(Probe *p, uint32_t n) {
  uint8_t b[] = {n, n >> 8, n >> 16, n >> 24};
  append_bytes(p->out, b, sizeof b);
}
static void field(Probe *p, GhosttyString s) {
  word(p, s.len);
  append_bytes(p->out, s.ptr, s.len);
}
static void string(Probe *p, const char *s) {
  field(p, (GhosttyString){(const uint8_t *)s, strlen(s)});
}

static void write_pty(GhosttyTerminal t, void *p, const uint8_t *data,
                      size_t len) {
  (void)t;
  byte(p, 'P');
  field(p, (GhosttyString){data, len});
}
static void bell(GhosttyTerminal t, void *p) {
  (void)t;
  byte(p, 'B');
}
static void hold(GhosttyTerminal t, void *p, bool held) {
  (void)t;
  byte(p, held ? 'H' : 'R');
}
static void title(GhosttyTerminal t, void *p) {
  GhosttyString s;
  CHECK(ghostty_terminal_get(t, GHOSTTY_TERMINAL_DATA_TITLE, &s));
  byte(p, 'T');
  field(p, s);
}
static void pwd(GhosttyTerminal t, void *p) {
  GhosttyString s;
  CHECK(ghostty_terminal_get(t, GHOSTTY_TERMINAL_DATA_PWD, &s));
  byte(p, 'D');
  field(p, s);
}
static void progress(GhosttyTerminal t, void *p,
                     const GhosttyTerminalProgressReport *r) {
  (void)t;
  char value[32];
  if (r->progress < 0)
    snprintf(value, sizeof value, "%d", r->state);
  else
    snprintf(value, sizeof value, "%d;%d", r->state, r->progress);
  byte(p, 'G');
  string(p, value);
}
static void status(GhosttyTerminal t, void *p,
                   const GhosttyTerminalProgramStatus *r) {
  (void)t;
  static const char *states[] = {"idle", "working", "done", "blocked", "error"};
  static const char *kinds[] = {"", "permission", "question", "auth"};
  if (r->state == GHOSTTY_PROGRAM_STATUS_STATE_CLEAR) {
    byte(p, 'C');
    field(p, r->id);
    return;
  }
  byte(p, 'S');
  string(p, states[r->state]);
  string(p, kinds[r->kind]);
  byte(p, r->progress);
  field(p, r->id);
  field(p, r->app);
  field(p, r->title);
  field(p, r->message);
}

// The host advertises a VT220 with ANSI color and firmware version 10.
// Pixel metrics become available on the first resize.
static bool attributes(GhosttyTerminal t, void *data,
                       GhosttyDeviceAttributes *out) {
  (void)t;
  (void)data;
  *out = (GhosttyDeviceAttributes){
      .primary = {GHOSTTY_DA_CONFORMANCE_VT220,
                  {GHOSTTY_DA_FEATURE_ANSI_COLOR},
                  1},
      .secondary = {GHOSTTY_DA_DEVICE_TYPE_VT220, 10, 0},
  };
  return true;
}

static bool size_report(GhosttyTerminal t, void *data,
                        GhosttySizeReportSize *out) {
  (void)t;
  *out = ((Probe *)data)->size;
  return out->columns != 0;
}

// A fixed in-memory host policy keeps tests independent of the OS clipboard.
static void clipboard_write(GhosttyTerminal t, void *data,
                            const GhosttyClipboardWrite *w) {
  (void)t;
  Probe *p = data;
  byte(p, 'W');
  string(p, w->location == GHOSTTY_CLIPBOARD_LOCATION_STANDARD ? "c" :
            w->location == GHOSTTY_CLIPBOARD_LOCATION_PRIMARY ? "p" : "s");
  if (w->contents_len)
    field(p, w->contents[0].data);
  else
    string(p, "");
  GhosttyClipboardWriteReply reply = {
      .size = sizeof reply, .result = GHOSTTY_CLIPBOARD_WRITE_RESULT_SUCCESS};
  w->reply(w, &reply);
}

static void clipboard_read(GhosttyTerminal t, void *data,
                           const GhosttyClipboardRead *r) {
  (void)t;
  (void)data;
  GhosttyClipboardContent content = {
      .mime = {(const uint8_t *)"text/plain", 10},
      .data = {(const uint8_t *)"ratty", 5}};
  bool text = false;
  for (size_t i = 0; i < r->mimes_len; ++i)
    if (r->mimes[i].len == 10 && !memcmp(r->mimes[i].ptr, "text/plain", 10))
      text = true;
  GhosttyClipboardReadReply reply = {
      .size = sizeof reply, .result = GHOSTTY_CLIPBOARD_READ_RESULT_SUCCESS,
      .contents = &content, .contents_len = text ? 1 : 0,
      .available = &content.mime, .available_len = r->list ? 1 : 0};
  r->reply(r, &reply);
}

// libghostty-vt delegates PNG decoding to a host callback.
static bool decode_png(void *user, const GhosttyAllocator *alloc,
                       const uint8_t *bytes, size_t len, GhosttySysImage *out) {
  (void)user;
  png_image image = {.version = PNG_IMAGE_VERSION};
  if (!png_image_begin_read_from_memory(&image, bytes, len))
    return false;
  image.format = PNG_FORMAT_RGBA;
  bool ok = false;
  if (image.width <= 16384 && image.height <= 16384) {
    size_t size = PNG_IMAGE_SIZE(image);
    uint8_t *pixels = ghostty_alloc(alloc, size);
    if (pixels && png_image_finish_read(&image, NULL, pixels, 0, NULL)) {
      *out = (GhosttySysImage){image.width, image.height, pixels, size};
      ok = true;
    } else if (pixels) {
      ghostty_free(alloc, pixels, size);
    }
  }
  png_image_free(&image);
  return ok;
}

static void install_callbacks(Probe *p) {
#define SET(key, value) CHECK(ghostty_terminal_set(p->t, GHOSTTY_TERMINAL_OPT_##key, value))
  SET(USERDATA, p);
  SET(DEVICE_ATTRIBUTES, attributes);
  SET(SIZE, size_report);
  SET(WRITE_PTY, write_pty);
  SET(BELL, bell);
  SET(CLIPBOARD_WRITE, clipboard_write);
  SET(CLIPBOARD_READ, clipboard_read);
  SET(RENDER_HOLD, hold);
  SET(TITLE_CHANGED, title);
  SET(PWD_CHANGED, pwd);
  SET(PROGRESS_REPORT, progress);
  SET(PROGRAM_STATUS, status);
#undef SET
}

Probe *probe_new(uint16_t cols, uint16_t rows, size_t history) {
  CHECK(ghostty_sys_set(GHOSTTY_SYS_OPT_DECODE_PNG, decode_png));
  Probe *p = calloc(1, sizeof *p);
  if (!p)
    abort();
  CHECK(ghostty_terminal_new(NULL, &p->t, cols, rows));
  size_t bytes = history ? SIZE_MAX : 0;
#define SET(key, value)                                                        \
  CHECK(ghostty_terminal_set(p->t, GHOSTTY_TERMINAL_OPT_##key, value))
  SET(SCROLLBACK_MAX_BYTES, &bytes);
  SET(SCROLLBACK_MAX_LINES, &history);
  GhosttyTerminalModeConfig clusters = {GHOSTTY_MODE_GRAPHEME_CLUSTER, true};
  SET(MODE_DEFAULT, &clusters);
  SET(MODE, &clusters);
  install_callbacks(p);
#undef SET
  return p;
}

static void release_terminal(Probe *p) {
  for (int i = 0; i < 2; ++i) {
    if (p->anchors[i])
      ghostty_tracked_grid_ref_free(p->anchors[i]);
    p->anchors[i] = NULL;
  }
  if (p->pointer)
    ghostty_mouse_event_free(p->pointer);
  if (p->mouse)
    ghostty_mouse_encoder_free(p->mouse);
  if (p->frame) {
    ghostty_render_state_row_cells_free(p->cells);
    ghostty_render_state_row_iterator_free(p->rows);
    ghostty_render_state_free(p->frame);
  }
  ghostty_terminal_free(p->t);
  p->mouse = NULL;
  p->pointer = NULL;
  p->frame = NULL;
  p->cells = NULL;
  p->rows = NULL;
  p->refresh_mouse = true;
  p->grid_cells = false;
}

void probe_free(Probe *p) {
  if (p->osc)
    ghostty_osc_free(p->osc);
  if (p->sgr)
    ghostty_sgr_free(p->sgr);
  release_terminal(p);
  free(p);
}

void probe_write(Probe *p, const uint8_t *data, size_t len, void *out) {
  p->out = out;
  ghostty_terminal_vt_write(p->t, data, len);
  p->refresh_mouse = true;
  p->out = NULL;
}
void probe_resize(Probe *p, const uint16_t *dims, void *out) {
  p->out = out;
  p->refresh_mouse = true;
  p->size = (GhosttySizeReportSize){dims[1], dims[0], dims[2], dims[3]};
  CHECK(ghostty_terminal_resize(p->t, dims[0], dims[1], dims[2], dims[3]));
  p->out = NULL;
}

static uint32_t color(GhosttyStyleColor c) {
  if (c.tag == GHOSTTY_STYLE_COLOR_PALETTE)
    return c.value.palette;
  if (c.tag == GHOSTTY_STYLE_COLOR_RGB) {
    GhosttyColorRgb rgb = c.value.rgb;
    return 0x01000000 | rgb.r << 16 | rgb.g << 8 | rgb.b;
  }
  return 256;
}

// The history API returns Unicode scalars while the renderer exports UTF-8.
static size_t utf8(uint8_t *dst, uint32_t c) {
  if (c < 128) {
    dst[0] = c;
    return 1;
  }
  size_t n = c < 2048 ? 2 : c < 65536 ? 3 : 4;
  for (size_t i = n - 1; i > 0; --i) {
    dst[i] = 128 | (c & 63);
    c >>= 6;
  }
  dst[0] = (n == 2 ? 192 : n == 3 ? 224 : 240) | c;
  return n;
}

#define RENDER(key, value)                                                     \
  CHECK(ghostty_render_state_row_cells_get(                                    \
      p->cells, GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_##key, value))
static void dump_cell(Probe *p, const GhosttyGridRef *ref) {
  GhosttyCell c;
  if (ref)
    CHECK(ghostty_grid_ref_cell(ref, &c));
  else
    RENDER(RAW, &c);
  GhosttyCellWide width;
  GhosttyCellContentTag tag;
  bool styled, text;
  CHECK(ghostty_cell_get(c, GHOSTTY_CELL_DATA_WIDE, &width));
  CHECK(ghostty_cell_get(c, GHOSTTY_CELL_DATA_CONTENT_TAG, &tag));
  CHECK(ghostty_cell_get(c, GHOSTTY_CELL_DATA_HAS_STYLING, &styled));
  CHECK(ghostty_cell_get(c, GHOSTTY_CELL_DATA_HAS_TEXT, &text));
  GhosttyStyle s = {0};
  if (styled) {
    if (ref)
      CHECK(ghostty_grid_ref_style(ref, &s));
    else
      RENDER(STYLE, &s);
  }
  if (tag == GHOSTTY_CELL_CONTENT_BG_COLOR_PALETTE) {
    s.bg_color.tag = GHOSTTY_STYLE_COLOR_PALETTE;
    CHECK(ghostty_cell_get(c, GHOSTTY_CELL_DATA_COLOR_PALETTE,
                           &s.bg_color.value.palette));
  } else if (tag == GHOSTTY_CELL_CONTENT_BG_COLOR_RGB) {
    s.bg_color.tag = GHOSTTY_STYLE_COLOR_RGB;
    CHECK(ghostty_cell_get(c, GHOSTTY_CELL_DATA_COLOR_RGB,
                           &s.bg_color.value.rgb));
  }
  byte(p, width);
  word(p, color(s.fg_color));
  word(p, color(s.bg_color));
  word(p, color(s.underline_color));
  unsigned f = s.flags, underline = GHOSTTY_STYLE_UNDERLINE(s);
  // Ratty places faint before italic and reserves bit 3 for underline.
  unsigned flags = (f & 1) | ((f & 2) << 1) | ((f & 4) >> 1) |
                   (underline ? 8 : 0) | ((f & 248) << 1);
  byte(p, flags);
  byte(p, flags >> 8);
  byte(p, underline);
  if (!text || width >= GHOSTTY_CELL_WIDE_SPACER_TAIL) {
    word(p, 0);
    return;
  }
  uint8_t data[1024];
  GhosttyBuffer buf = {data, sizeof data, 0};
  if (ref) {
    uint32_t scalars[sizeof data / 4];
    size_t n;
    CHECK(ghostty_grid_ref_graphemes(ref, scalars, sizeof data / 4, &n));
    for (size_t i = 0; i < n; ++i)
      buf.len += utf8(data + buf.len, scalars[i]);
  } else
    RENDER(GRAPHEMES_UTF8, &buf);
  field(p, (GhosttyString){data, buf.len});
}

static void wrap(Probe *p, GhosttyRow row) {
  bool wrapped;
  CHECK(ghostty_row_get(row, GHOSTTY_ROW_DATA_WRAP, &wrapped));
  byte(p, wrapped);
}

void probe_dump(Probe *p, void *out) {
  p->out = out;
  uint16_t x, y, cols;
  bool visible, pending;
  GhosttyTerminalScreen screen;
  size_t history;
  const GhosttyTerminalData keys[] = {
      GHOSTTY_TERMINAL_DATA_CURSOR_X, GHOSTTY_TERMINAL_DATA_CURSOR_Y,
      GHOSTTY_TERMINAL_DATA_CURSOR_VISIBLE, GHOSTTY_TERMINAL_DATA_CURSOR_PENDING_WRAP,
      GHOSTTY_TERMINAL_DATA_ACTIVE_SCREEN, GHOSTTY_TERMINAL_DATA_SCROLLBACK_ROWS,
      GHOSTTY_TERMINAL_DATA_COLS};
  void *values[] = {&x, &y, &visible, &pending, &screen, &history, &cols};
  size_t count = sizeof keys / sizeof *keys, written;
  CHECK(ghostty_terminal_get_multi(p->t, count, keys, values, &written));
  if (written != count)
    abort();
  word(p, (uint32_t)x | ((uint32_t)y << 16));
  byte(p, visible);
  byte(p, pending);
  byte(p, screen == GHOSTTY_TERMINAL_SCREEN_ALTERNATE);
  word(p, history);

  if (!p->frame) {
    CHECK(ghostty_render_state_new(NULL, &p->frame));
    CHECK(ghostty_render_state_row_iterator_new(NULL, &p->rows));
    CHECK(ghostty_render_state_row_cells_new(NULL, &p->cells));
  }
  CHECK(ghostty_render_state_update(p->frame, p->t));
  CHECK(ghostty_render_state_get(
      p->frame, GHOSTTY_RENDER_STATE_DATA_ROW_ITERATOR, &p->rows));
  uint16_t row_index = 0;
  while (ghostty_render_state_row_iterator_next(p->rows)) {
    GhosttyRow row;
    CHECK(ghostty_render_state_row_get(
        p->rows, GHOSTTY_RENDER_STATE_ROW_DATA_RAW, &row));
    wrap(p, row);
    CHECK(ghostty_render_state_row_get(
        p->rows, GHOSTTY_RENDER_STATE_ROW_DATA_CELLS, &p->cells));
    // Replacing a wrapped glyph may change the preceding spacer without
    // invalidating its cached render row. Read the margin from the grid.
    uint16_t column = 0;
    while (ghostty_render_state_row_cells_next(p->cells)) {
      if (++column == cols || p->grid_cells) {
        GhosttyPoint pt = {.tag = GHOSTTY_POINT_TAG_VIEWPORT,
                           .value.coordinate = {column - 1, row_index}};
        GhosttyGridRef ref;
        CHECK(ghostty_terminal_grid_ref(p->t, pt, &ref));
        dump_cell(p, &ref);
      } else
        dump_cell(p, NULL);
    }
    ++row_index;
  }
  for (size_t j = 0; j < history; ++j) {
    for (uint16_t i = 0; i < cols; ++i) {
      GhosttyPoint pt = {.tag = GHOSTTY_POINT_TAG_HISTORY,
                         .value.coordinate = {i, j}};
      GhosttyGridRef ref;
      CHECK(ghostty_terminal_grid_ref(p->t, pt, &ref));
      if (!i) {
        GhosttyRow row;
        CHECK(ghostty_grid_ref_row(&ref, &row));
        wrap(p, row);
      }
      dump_cell(p, &ref);
    }
  }
  p->out = NULL;
}

// Encode host events using only values negotiated on this terminal.
static bool mode(Probe *p, GhosttyMode id) {
  GhosttyTerminalModeConfig setting = {id, false};
  CHECK(ghostty_terminal_get(p->t, GHOSTTY_TERMINAL_DATA_MODE, &setting));
  return setting.value;
}

// A writer may split the same output across arbitrary writer calls.
static bool compare_chunk(void *ctx, const uint8_t *data, size_t len) {
  GhosttyString *remaining = ctx;
  if (!len)
    return true;
  if (len > remaining->len || memcmp(remaining->ptr, data, len))
    abort();
  remaining->ptr += len;
  remaining->len -= len;
  return true;
}

// Force boundaries inside both the snapshot header and the history records.
static bool read_snapshot(void *ctx, uint8_t *data, size_t cap, size_t *n) {
  GhosttyString *src = ctx;
  size_t len = cap < 17 ? cap : 17;
  *n = len < src->len ? len : src->len;
  memcpy(data, src->ptr, *n);
  src->ptr += *n;
  src->len -= *n;
  return true;
}

static bool read_text(void *ctx, GhosttyString mime, GhosttyWriter writer) {
  const GhosttyString *text = ctx;
  return mime.len == 10 && memcmp(mime.ptr, "text/plain", 10) == 0 &&
         writer.write(writer.userdata, text->ptr, text->len);
}

static void selection_points(Probe *p, const GhosttySelection *selection) {
  for (int j = 0; j < 2; ++j) {
    GhosttyPointCoordinate pt;
    CHECK(ghostty_terminal_point_from_grid_ref(p->t, j ? &selection->end : &selection->start,
                                              GHOSTTY_POINT_TAG_SCREEN, &pt));
    word(p, pt.x);
    word(p, pt.y);
  }
}

// Exercise incremental search independently of the blocking count query.
// Walk past both ends with scrolling disabled so later probes see the same grid.
static void search_ranges(Probe *p, GhosttySearch search) {
  GhosttySearchScroll scroll = GHOSTTY_SEARCH_SCROLL_NONE;
  CHECK(ghostty_search_set(search, GHOSTTY_SEARCH_OPT_SELECT_SCROLL, &scroll));
  GhosttySearchStatus status = GHOSTTY_SEARCH_STATUS_FEED_REQUIRED;
  do {
    if (status == GHOSTTY_SEARCH_STATUS_FEED_REQUIRED)
      CHECK(ghostty_search_feed(search));
    CHECK(ghostty_search_tick(search, &status));
  } while (status != GHOSTTY_SEARCH_STATUS_COMPLETE);
  size_t count;
  CHECK(ghostty_search_get(search, GHOSTTY_SEARCH_DATA_TOTAL_MATCHES, &count));
  for (int reverse = 0; reverse < 2; ++reverse) {
    for (size_t i = 0; i <= count; ++i) {
      GhosttyResult result = reverse ? ghostty_search_select_prev(search)
                                     : ghostty_search_select_next(search);
      if (!count && result == GHOSTTY_NO_VALUE)
        break;
      CHECK(result);
      GhosttySelection match;
      size_t index, written;
      GhosttySearchData keys[] = {GHOSTTY_SEARCH_DATA_SELECTED_INDEX,
                                  GHOSTTY_SEARCH_DATA_SELECTED_MATCH};
      void *values[] = {&index, &match};
      CHECK(ghostty_search_get_multi(search, 2, keys, values, &written));
      if (written != 2 || index >= count)
        abort();
      word(p, index);
      selection_points(p, &match);
    }
  }
}

// Read a second frame with the split update API. Mark just the requested
// parity dirty and return the selected rows in reverse column order.
static void render_parity(Probe *p, uint8_t parity) {
  if (!p->frame || parity > 1)
    abort();
  CHECK(ghostty_render_state_begin_update(p->frame, p->t));
  CHECK(ghostty_render_state_end_update(p->frame));
  CHECK(ghostty_render_state_clean(p->frame));
  const GhosttyRenderStateData keys[] = {
      GHOSTTY_RENDER_STATE_DATA_ROWS, GHOSTTY_RENDER_STATE_DATA_COLS,
      GHOSTTY_RENDER_STATE_DATA_ROW_ITERATOR};
  uint16_t rows, cols, y;
  size_t n;
  void *values[] = {&rows, &cols, &p->rows};
  CHECK(ghostty_render_state_get_multi(p->frame, 3, keys, values, &n));
  if (n != 3 || ghostty_render_state_row_iterator_next_dirty(p->rows, &y))
    abort();
  CHECK(ghostty_render_state_get(
      p->frame, GHOSTTY_RENDER_STATE_DATA_ROW_ITERATOR, &p->rows));
  for (uint16_t i = 0; i < rows; ++i) {
    if (!ghostty_render_state_row_iterator_next(p->rows))
      abort();
    bool dirty = i % 2 == parity;
    CHECK(ghostty_render_state_row_set(
        p->rows, GHOSTTY_RENDER_STATE_ROW_OPT_DIRTY, &dirty));
  }
  GhosttyRenderStateDirty partial = GHOSTTY_RENDER_STATE_DIRTY_PARTIAL;
  CHECK(ghostty_render_state_set(
      p->frame, GHOSTTY_RENDER_STATE_OPT_DIRTY, &partial));
  CHECK(ghostty_render_state_get(
      p->frame, GHOSTTY_RENDER_STATE_DATA_ROW_ITERATOR, &p->rows));
  while (ghostty_render_state_row_iterator_next_dirty(p->rows, &y)) {
    int32_t pos;
    const GhosttyRenderStateRowData row_keys[] = {
        GHOSTTY_RENDER_STATE_ROW_DATA_VIEWPORT_Y, GHOSTTY_RENDER_STATE_ROW_DATA_CELLS};
    void *row_values[] = {&pos, &p->cells};
    CHECK(ghostty_render_state_row_get_multi(p->rows, 2, row_keys, row_values, &n));
    if (n != 2 || pos != y)
      abort();
    word(p, y);
    for (uint16_t x = cols; x; --x) {
      CHECK(ghostty_render_state_row_cells_select(p->cells, x - 1));
      GhosttyCell raw;
      uint32_t length;
      const GhosttyRenderStateRowCellsData cell_keys[] = {
          GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_RAW,
          GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_GRAPHEMES_LEN};
      void *cell_values[] = {&raw, &length};
      CHECK(ghostty_render_state_row_cells_get_multi(
          p->cells, 2, cell_keys, cell_values, &n));
      if (n != 2)
        abort();
      GhosttyCellWide wide;
      CHECK(ghostty_cell_get(raw, GHOSTTY_CELL_DATA_WIDE, &wide));
      byte(p, wide);
      word(p, length);
    }
  }
}

// Deliver timed press/release pairs at one cell. Verify gesture state before
// returning the last word or line selection through the ordinary probe format.
static GhosttyResult repeated_click(Probe *p, GhosttyGridRef ref, uint8_t count,
                                    GhosttySelection *selection) {
  GhosttySelectionGesture gesture;
  GhosttySelectionGestureEvent press, release;
  CHECK(ghostty_selection_gesture_new(NULL, &gesture));
  CHECK(ghostty_selection_gesture_event_new(
      NULL, &press, GHOSTTY_SELECTION_GESTURE_EVENT_TYPE_PRESS));
  CHECK(ghostty_selection_gesture_event_new(
      NULL, &release, GHOSTTY_SELECTION_GESTURE_EVENT_TYPE_RELEASE));
  CHECK(ghostty_selection_gesture_event_set(press, GHOSTTY_SELECTION_GESTURE_EVENT_OPT_REF, &ref));
  CHECK(ghostty_selection_gesture_event_set(release, GHOSTTY_SELECTION_GESTURE_EVENT_OPT_REF, &ref));
  uint64_t interval = 500000000;
  CHECK(ghostty_selection_gesture_event_set(
      press, GHOSTTY_SELECTION_GESTURE_EVENT_OPT_REPEAT_INTERVAL_NS, &interval));
  GhosttyResult result = GHOSTTY_NO_VALUE;
  for (uint8_t i = 1; i <= count; ++i) {
    uint64_t time = i * 100000000;
    CHECK(ghostty_selection_gesture_event_set(
        press, GHOSTTY_SELECTION_GESTURE_EVENT_OPT_TIME_NS, &time));
    result = ghostty_selection_gesture_event(gesture, p->t, press, selection);
    if (result != GHOSTTY_NO_VALUE)
      CHECK(result);
    uint8_t clicks;
    bool dragged;
    GhosttySelectionGestureBehavior behavior;
    GhosttySelectionGestureData keys[] = {GHOSTTY_SELECTION_GESTURE_DATA_CLICK_COUNT,
                                          GHOSTTY_SELECTION_GESTURE_DATA_DRAGGED,
                                          GHOSTTY_SELECTION_GESTURE_DATA_BEHAVIOR};
    void *values[] = {&clicks, &dragged, &behavior};
    size_t n;
    CHECK(ghostty_selection_gesture_get_multi(gesture, p->t, 3, keys, values, &n));
    if (n != 3 || clicks != i || dragged || (unsigned)behavior != i - 1u)
      abort();
    if (ghostty_selection_gesture_event(gesture, p->t, release, NULL) != GHOSTTY_NO_VALUE)
      abort();
  }
  ghostty_selection_gesture_reset(gesture, p->t);
  uint8_t clicks;
  CHECK(ghostty_selection_gesture_get(
      gesture, p->t, GHOSTTY_SELECTION_GESTURE_DATA_CLICK_COUNT, &clicks));
  if (clicks)
    abort();
  ghostty_selection_gesture_event_free(press);
  ghostty_selection_gesture_event_free(release);
  ghostty_selection_gesture_free(gesture, p->t);
  return result;
}

void probe_input(Probe *p, const uint8_t *data, size_t len, void *out) {
  uint8_t buf[32768];
  size_t n = 0;
  switch (data[0]) {
  case 'i': {
    const char *json = ghostty_type_json();
    append_bytes(out, (const uint8_t *)json, strlen(json));
    return;
  }
  case 'B': {
    if (len < 3)
      abort();
    GhosttyTerminalWriteStop stop;
    ghostty_sized_init(&stop, sizeof stop);
    p->out = out;
    CHECK(ghostty_terminal_vt_write_until(p->t, data + 2, len - 2, data[1], &stop));
    p->refresh_mouse = true;
    word(p, stop.consumed);
    word(p, stop.reached);
    p->out = NULL;
    return;
  }
  case 'b': {
    if (len != 2)
      abort();
    GhosttyTerminalScrollViewport view = {.tag = GHOSTTY_TERMINAL_SCROLL_VIEWPORT_ROW,
                                          .value.row = data[1]};
    if (data[1] == 255)
      view.tag = GHOSTTY_TERMINAL_SCROLL_VIEWPORT_BOTTOM;
    CHECK(ghostty_terminal_scroll_viewport(p->t, view));
    GhosttyTerminalScrollbar scroll;
    CHECK(ghostty_terminal_get(p->t, GHOSTTY_TERMINAL_DATA_SCROLLBAR, &scroll));
    p->out = out;
    word(p, scroll.total);
    word(p, scroll.offset);
    word(p, scroll.len);
    p->out = NULL;
    return;
  }
  case 'C': {
    if (len != 2 || data[1] > 1)
      abort();
    uint64_t token;
    GhosttyTerminalCompressionResult state;
    CHECK(ghostty_terminal_compression_activity(p->t, &token));
    CHECK(ghostty_terminal_compress(p->t, data[1], &state));
    append_bytes(out, (const uint8_t *)&token, sizeof token);
    buf[0] = state;
    append_bytes(out, buf, 1);
    return;
  }
  case 't': {
    if (len != 5)
      abort();
    GhosttyKittyGraphics graphics;
    CHECK(ghostty_terminal_get(p->t, GHOSTTY_TERMINAL_DATA_KITTY_GRAPHICS, &graphics));
    uint32_t now;
    memcpy(&now, data + 1, sizeof now);
    uint64_t next;
    GhosttyResult rc = ghostty_kitty_graphics_animation_tick(graphics, now, &next);
    if (rc == GHOSTTY_NO_VALUE)
      return;
    CHECK(rc);
    append_bytes(out, (const uint8_t *)&next, sizeof next);
    return;
  }
  case 'f':
    if (len != 2 || data[1] > 1)
      abort();
    if (mode(p, GHOSTTY_MODE_REPORT_COLOR_SCHEME))
      CHECK(ghostty_color_scheme_report_encode(data[1], buf, sizeof buf, &n));
    break;
  case 'x': {
    const GhosttyColorX11Entry *names = ghostty_color_x11_names();
    size_t count = ghostty_color_x11_name_count();
    p->out = out;
    word(p, count);
    for (size_t i = 0; i < count; ++i) {
      string(p, names[i].name);
      ghostty_color_rgb_get(&names[i].color, buf, buf + 1, buf + 2);
      append_bytes(out, buf, 3);
    }
    p->out = NULL;
    return;
  }
  case 'p': {
    GhosttyColorRgb base[256], palette[256];
    ghostty_color_palette_default(base);
    if (len != 2 || data[1] > 2)
      abort();
    if (data[1])
      ghostty_color_palette_generate(base, NULL, &base[15], &base[0], data[1] == 2, palette);
    for (size_t i = 0; i < 256; ++i) {
      GhosttyColorRgb *color = data[1] ? &palette[i] : &base[i];
      ghostty_color_rgb_get(color, buf, buf + 1, buf + 2);
      append_bytes(out, buf, 3);
      double metrics[] = {ghostty_color_luminance(color),
                          ghostty_color_perceived_luminance(color),
                          ghostty_color_contrast(color, &base[0])};
      append_bytes(out, (const uint8_t *)metrics, sizeof metrics);
    }
    return;
  }
  case 'v': {
    const GhosttyBuildInfo keys[] = {GHOSTTY_BUILD_INFO_VERSION_MAJOR,
                                     GHOSTTY_BUILD_INFO_VERSION_MINOR,
                                     GHOSTTY_BUILD_INFO_VERSION_PATCH};
    for (size_t i = 0; i < 3; ++i) {
      size_t part;
      CHECK(ghostty_build_info(keys[i], &part));
      if (part > 255)
        abort();
      buf[i] = (uint8_t)part;
    }
    append_bytes(out, buf, 3);
    const char *version = ghostty_version();
    append_bytes(out, (const uint8_t *)version, strlen(version));
    return;
  }
  case 'Z':
    // A legacy zero-width attachment can leave the render cache stale.
    // Read viewport cells directly for mode transition comparisons.
    p->grid_cells = true;
    return;
  case 'X': {
    if (len != 5)
      abort();
    uint32_t start;
    memcpy(&start, data + 1, 4);
    if (start > 0x10f000 || start % 4096 != 0)
      abort();
    for (uint32_t i = 0; i < 4096; i++) {
      uint32_t cp = start + i;
      if (cp < 0xd800 || cp > 0xdfff)
        buf[n++] = ghostty_unicode_codepoint_width(cp);
    }
    append_bytes(out, buf, n);
    return;
  }
  case 'u': {
    uint32_t scalars[128];
    size_t count = (len - 1) / 4;
    if (!count || count > 128 || len != 1 + 4 * count)
      abort();
    memcpy(scalars, data + 1, 4 * count);
    buf[0] = ghostty_unicode_codepoint_width(scalars[0]);
    buf[1] = ghostty_unicode_grapheme_width(scalars, count, &buf[2]);
    append_bytes(out, buf, 3);
    return;
  }
  case 'c': {
    // Compare the config parser with the direct color parser, then use
    // the resulting index and RGB channels in independent SGR sequences.
    const char *entry = (const char *)data + 1;
    const char *equal = memchr(entry, '=', len - 1);
    if (!equal)
      abort();
    GhosttyColorRgb rgb, parsed;
    CHECK(ghostty_color_parse_palette_entry(entry, len - 1, buf, &rgb));
    const char *name = equal + 1;
    size_t size = len - 1 - (name - entry);
    CHECK(ghostty_color_parse(name, size, &parsed));
    if (memcmp(&rgb, &parsed, sizeof rgb))
      abort();
    if (size && *name != '#') {
      CHECK(ghostty_color_parse_x11(name, size, &parsed));
      if (memcmp(&rgb, &parsed, sizeof rgb))
        abort();
    }
    ghostty_color_rgb_get(&rgb, buf + 1, buf + 2, buf + 3);
    append_bytes(out, buf, 4);
    return;
  }
  case 'd':
    if (len != 2)
      abort();
    p->out = out;
    render_parity(p, data[1]);
    p->out = NULL;
    return;
  case 'o': {
    if (len < 3)
      abort();
    if (!p->osc)
      CHECK(ghostty_osc_new(NULL, &p->osc));
    ghostty_osc_reset(p->osc);
    size_t limit = 24;
    CHECK(ghostty_osc_set(p->osc, GHOSTTY_OSC_OPT_UNKNOWN_MAX_BYTES, &limit));
    for (size_t i = 2; i < len; ++i)
      ghostty_osc_next(p->osc, data[i]);
    GhosttyOscCommand command = ghostty_osc_end(p->osc, data[1]);
    GhosttyString text;
    bool truncated = false;
    switch (ghostty_osc_command_type(command)) {
    case GHOSTTY_OSC_COMMAND_CHANGE_WINDOW_TITLE:
      CHECK(ghostty_osc_command_data(command, GHOSTTY_OSC_DATA_CHANGE_WINDOW_TITLE_STR, &text));
      buf[n++] = 'T';
      break;
    case GHOSTTY_OSC_COMMAND_UNKNOWN:
      CHECK(ghostty_osc_command_data(command, GHOSTTY_OSC_DATA_UNKNOWN_CONTENT, &text));
      CHECK(ghostty_osc_command_data(command, GHOSTTY_OSC_DATA_UNKNOWN_TRUNCATED, &truncated));
      buf[n++] = truncated ? '+' : '?';
      break;
    default:
      abort();
    }
    append_bytes(out, buf, n);
    append_bytes(out, text.ptr, text.len);
    return;
  }
  case 's': {
    // The oracle accepts one semicolon-separated list of little-endian u16s.
    uint16_t params[64];
    size_t count = (len - 1) / 2;
    if (!count || count > 64 || len != 1 + 2 * count)
      abort();
    for (size_t i = 0; i < count; ++i)
      params[i] = data[1 + 2*i] | data[2 + 2*i] << 8;
    if (!p->sgr)
      CHECK(ghostty_sgr_new(NULL, &p->sgr));
    ghostty_sgr_reset(p->sgr);
    CHECK(ghostty_sgr_set_params(p->sgr, params, NULL, count));
    GhosttySgrAttribute attr;
    while (ghostty_sgr_next(p->sgr, &attr)) {
      GhosttySgrAttributeTag tag = ghostty_sgr_attribute_tag(&attr);
      GhosttySgrAttributeValue *value = ghostty_sgr_attribute_value(&attr);
      buf[n++] = tag;
      switch (tag) {
      case GHOSTTY_SGR_ATTR_FG_256:
        buf[n++] = value->fg_256;
        break;
      case GHOSTTY_SGR_ATTR_BG_256:
        buf[n++] = value->bg_256;
        break;
      case GHOSTTY_SGR_ATTR_DIRECT_COLOR_FG:
      case GHOSTTY_SGR_ATTR_DIRECT_COLOR_BG: {
        GhosttyColorRgb rgb = tag == GHOSTTY_SGR_ATTR_DIRECT_COLOR_FG
            ? value->direct_color_fg : value->direct_color_bg;
        buf[n++] = rgb.r;
        buf[n++] = rgb.g;
        buf[n++] = rgb.b;
        break;
      }
      case GHOSTTY_SGR_ATTR_UNKNOWN: {
        const uint16_t *full, *partial;
        size_t all = ghostty_sgr_unknown_full(value->unknown, &full);
        size_t tail = ghostty_sgr_unknown_partial(value->unknown, &partial);
        if (all != count || !tail || tail > count ||
            memcmp(params, full, count * sizeof(uint16_t)) ||
            memcmp(params + count - tail, partial, tail * sizeof(uint16_t)))
          abort();
        buf[n++] = tail;
        break;
      }
      default:
        break;
      }
    }
    // The parameters live on this stack frame.
    ghostty_sgr_reset(p->sgr);
    break;
  }
  case 'r':
    p->out = out;
    ghostty_terminal_reset(p->t);
    p->refresh_mouse = true;
    p->out = NULL;
    return;
  case 'q': {
    if (len != 5)
      abort();
    GhosttyMode id = ghostty_mode_new(data[1] | data[2] << 8, data[3] != 0);
    CHECK(ghostty_mode_report_encode(id, data[4], buf, sizeof buf, &n));
    break;
  }
  case 'z':
    if (len != 2)
      abort();
    CHECK(ghostty_size_report_encode(data[1], &p->size, buf, sizeof buf, &n));
    break;
  case 'J': {
    // Opt in before writing the first byte of a migration test.
    size_t limit = 65536;
    CHECK(ghostty_terminal_set(p->t, GHOSTTY_TERMINAL_OPT_CONTINUATION_MAX_BYTES, &limit));
    return;
  }
  case 'U': {
    // The continuation belongs to the reference engine, not its host.
    uint8_t *bytes;
    size_t size;
    CHECK(ghostty_terminal_continuation_alloc(p->t, NULL, &bytes, &size));
    if (size > sizeof buf)
      abort();
    CHECK(ghostty_terminal_continuation_buf(p->t, buf, sizeof buf, &n));
    if (n != size || (n && memcmp(buf, bytes, n)))
      abort();
    GhosttyString remaining = {buf, n};
    GhosttyWriter writer = {.write = compare_chunk, .userdata = &remaining};
    CHECK(ghostty_terminal_continuation_write(p->t, writer));
    if (remaining.len)
      abort();
    if (n)
      append_bytes(out, buf, n);
    ghostty_free(NULL, bytes, size);
    return;
  }
  case 'W':
  case 'V': {
    uint8_t *image;
    size_t size;
    CHECK(ghostty_snapshot_encode_alloc(p->t, NULL, &image, &size));
    if (data[0] == 'W') {
      uint8_t *local = malloc(size);
      if (!local)
        abort();
      CHECK(ghostty_snapshot_encode_buf(p->t, local, size, &n));
      if (n != size || memcmp(local, image, size))
        abort();
      free(local);
    }
    GhosttySnapshotDecoder decoder;
    GhosttyString source = {.ptr = image, .len = size};
    if (data[0] == 'W') {
      GhosttyString remaining = source;
      GhosttyWriter writer = {.write = compare_chunk, .userdata = &remaining};
      CHECK(ghostty_snapshot_encode(p->t, writer));
      if (remaining.len)
        abort();
      GhosttyReader reader = {.read = read_snapshot, .userdata = &source};
      CHECK(ghostty_snapshot_decoder_new(NULL, &decoder, reader));
    } else {
      CHECK(ghostty_snapshot_decoder_new_buf(NULL, &decoder, image, size));
    }
    bool retain = true;
    CHECK(ghostty_snapshot_decoder_set(decoder, GHOSTTY_SNAPSHOT_DECODER_OPT_RETAIN_CONTINUATION, &retain));
    GhosttyTerminal restored;
    if (data[0] == 'V') {
      CHECK(ghostty_snapshot_decoder_decode(decoder, &restored));
    } else {
      CHECK(ghostty_snapshot_decoder_ready(decoder, &restored));
      size_t ready;
      CHECK(ghostty_snapshot_decoder_get(
          decoder, GHOSTTY_SNAPSHOT_DECODER_DATA_SOURCE_OFFSET, &ready));
      if (!ready || ready > size)
        abort();
      GhosttyResult rc;
      do {
        rc = ghostty_snapshot_decoder_next(decoder);
      } while (rc == GHOSTTY_SUCCESS);
      if (rc != GHOSTTY_NO_VALUE)
        abort();
    }
    size_t offset, written;
    bool retained;
    const GhosttySnapshotDecoderData keys[] = {
        GHOSTTY_SNAPSHOT_DECODER_DATA_SOURCE_OFFSET,
        GHOSTTY_SNAPSHOT_DECODER_DATA_RETAIN_CONTINUATION};
    void *values[] = {&offset, &retained};
    CHECK(ghostty_snapshot_decoder_get_multi(decoder, 2, keys, values, &written));
    if (written != 2 || offset != size || !retained ||
        (data[0] == 'W' && source.len))
      abort();
    ghostty_snapshot_decoder_free(decoder);
    ghostty_free(NULL, image, size);
    release_terminal(p);
    p->t = restored;
    install_callbacks(p);
    probe_dump(p, out);
    return;
  }
  case 'I': {
    // Inspect visible placements after the frame update, independently of
    // the Kitty storage iterator used for the ordinary graphics comparison.
    if (!p->frame)
      abort();
    GhosttyRenderStateImageIterator it;
    CHECK(ghostty_render_state_image_iterator_new(NULL, &it));
    CHECK(ghostty_render_state_get(p->frame, GHOSTTY_RENDER_STATE_DATA_IMAGE_ITERATOR, &it));
    p->out = out;
    while (ghostty_render_state_image_iterator_next(it)) {
      uint32_t image, placement, cols, rows;
      int32_t z, x, y;
      GhosttyRenderStateImageData keys[] = {
          GHOSTTY_RENDER_STATE_IMAGE_DATA_KITTY_PLACEMENT_ID, GHOSTTY_RENDER_STATE_IMAGE_DATA_Z,
          GHOSTTY_RENDER_STATE_IMAGE_DATA_GRID_COLS, GHOSTTY_RENDER_STATE_IMAGE_DATA_GRID_ROWS,
          GHOSTTY_RENDER_STATE_IMAGE_DATA_VIEWPORT_COL, GHOSTTY_RENDER_STATE_IMAGE_DATA_VIEWPORT_ROW};
      void *values[] = {&placement, &z, &cols, &rows, &x, &y};
      size_t written;
      CHECK(ghostty_render_state_image_get(it, GHOSTTY_RENDER_STATE_IMAGE_DATA_IMAGE_ID, &image));
      CHECK(ghostty_render_state_image_get_multi(it, 6, keys, values, &written));
      if (written != 6)
        abort();
      word(p, image);
      word(p, placement);
      word(p, z);
      word(p, cols);
      word(p, rows);
      word(p, x);
      word(p, y);
    }
    ghostty_render_state_image_iterator_free(it);
    p->out = NULL;
    return;
  }
  case 'R': {
    if (len != 2 || data[1] > 2)
      abort();
    GhosttyKittyGraphics g;
    CHECK(ghostty_terminal_get(p->t, GHOSTTY_TERMINAL_DATA_KITTY_GRAPHICS, &g));
    GhosttyKittyGraphicsPlacementIterator it;
    CHECK(ghostty_kitty_graphics_placement_iterator_new(NULL, &it));
    CHECK(ghostty_kitty_graphics_get(g, GHOSTTY_KITTY_GRAPHICS_DATA_PLACEMENT_ITERATOR, &it));
    const uint32_t layers[] = {GHOSTTY_IMAGE_LAYER_MASK_BELOW_BACKGROUND,
                               GHOSTTY_IMAGE_LAYER_MASK_BELOW_TEXT,
                               GHOSTTY_IMAGE_LAYER_MASK_ABOVE_TEXT};
    CHECK(ghostty_kitty_graphics_placement_iterator_set(
        it, GHOSTTY_KITTY_GRAPHICS_PLACEMENT_ITERATOR_OPT_LAYER, &layers[data[1]]));
    p->out = out;
    while (ghostty_kitty_graphics_placement_next(it)) {
      uint32_t id;
      CHECK(ghostty_kitty_graphics_placement_get(
          it, GHOSTTY_KITTY_GRAPHICS_PLACEMENT_DATA_IMAGE_ID, &id));
      GhosttySelection rect;
      CHECK(ghostty_kitty_graphics_placement_rect(
          it, ghostty_kitty_graphics_image(g, id), p->t, &rect));
      if (!rect.rectangle)
        abort();
      word(p, id);
      selection_points(p, &rect);
    }
    ghostty_kitty_graphics_placement_iterator_free(it);
    p->out = NULL;
    return;
  }
  case 'G': {
    if (len != 5)
      abort();
    uint32_t id;
    memcpy(&id, data + 1, sizeof id);
    GhosttyKittyGraphics g;
    CHECK(ghostty_terminal_get(p->t, GHOSTTY_TERMINAL_DATA_KITTY_GRAPHICS, &g));
    GhosttyKittyGraphicsImage image = ghostty_kitty_graphics_image(g, id);
    if (!image)
      return;
    p->out = out;
    GhosttyString pixels;
    GhosttyKittyImageFormat format;
    uint32_t width, height;
    CHECK(ghostty_kitty_graphics_image_get(image, GHOSTTY_KITTY_GRAPHICS_IMAGE_DATA_PIXELS, &pixels));
    GhosttyKittyGraphicsImageData fields[] = {GHOSTTY_KITTY_GRAPHICS_IMAGE_DATA_WIDTH,
                                              GHOSTTY_KITTY_GRAPHICS_IMAGE_DATA_HEIGHT,
                                              GHOSTTY_KITTY_GRAPHICS_IMAGE_DATA_FORMAT};
    void *values[] = {&width, &height, &format};
    size_t written;
    CHECK(ghostty_kitty_graphics_image_get_multi(image, 3, fields, values, &written));
    if (written != 3)
      abort();
    word(p, width);
    word(p, height);
    if (format == GHOSTTY_KITTY_IMAGE_FORMAT_RGB) {
      for (size_t i = 0; i < pixels.len; i += 3) {
        append_bytes(out, pixels.ptr + i, 3);
        byte(p, 255);
      }
    } else {
      append_bytes(out, pixels.ptr, pixels.len);
    }
    GhosttyKittyGraphicsPlacementIterator it;
    CHECK(ghostty_kitty_graphics_placement_iterator_new(NULL, &it));
    CHECK(ghostty_kitty_graphics_get(g, GHOSTTY_KITTY_GRAPHICS_DATA_PLACEMENT_ITERATOR, &it));
    while (ghostty_kitty_graphics_placement_next(it)) {
      uint32_t image_id, placement, ox, oy;
      int32_t z;
      CHECK(ghostty_kitty_graphics_placement_get(it, GHOSTTY_KITTY_GRAPHICS_PLACEMENT_DATA_IMAGE_ID,
                                                 &image_id));
      if (image_id != id)
        continue;
      GhosttyKittyGraphicsPlacementData keys[] = {GHOSTTY_KITTY_GRAPHICS_PLACEMENT_DATA_PLACEMENT_ID,
                                                  GHOSTTY_KITTY_GRAPHICS_PLACEMENT_DATA_Z,
                                                  GHOSTTY_KITTY_GRAPHICS_PLACEMENT_DATA_X_OFFSET,
                                                  GHOSTTY_KITTY_GRAPHICS_PLACEMENT_DATA_Y_OFFSET};
      void *attributes[] = {&placement, &z, &ox, &oy};
      CHECK(ghostty_kitty_graphics_placement_get_multi(it, 4, keys, attributes, &written));
      if (written != 4)
        abort();
      GhosttyKittyGraphicsPlacementRenderInfo info =
          GHOSTTY_INIT_SIZED(GhosttyKittyGraphicsPlacementRenderInfo);
      CHECK(ghostty_kitty_graphics_placement_render_info(it, image, p->t, &info));
      // Verify that both reference paths agree before comparing with Ratty.
      uint32_t w, h, x, y;
      int32_t col, row;
      CHECK(ghostty_kitty_graphics_placement_pixel_size(it, image, p->t, &w, &h));
      if (w != info.pixel_width || h != info.pixel_height)
        abort();
      CHECK(ghostty_kitty_graphics_placement_grid_size(it, image, p->t, &w, &h));
      if (w != info.grid_cols || h != info.grid_rows)
        abort();
      CHECK(ghostty_kitty_graphics_placement_source_rect(it, image, &x, &y, &w, &h));
      if (x != info.source_x || y != info.source_y || w != info.source_width || h != info.source_height)
        abort();
      GhosttyResult pos = ghostty_kitty_graphics_placement_viewport_pos(it, image, p->t, &col, &row);
      if (info.viewport_visible) {
        CHECK(pos);
        if (col != info.viewport_col || row != info.viewport_row)
          abort();
      } else if (pos != GHOSTTY_NO_VALUE) {
        abort();
      }
      word(p, placement);
      word(p, z);
      word(p, info.grid_cols);
      word(p, info.grid_rows);
      word(p, info.viewport_visible);
      word(p, info.viewport_visible ? info.viewport_col : 0);
      word(p, info.viewport_visible ? info.viewport_row : 0);
      word(p, info.pixel_width);
      word(p, info.pixel_height);
      word(p, info.source_x);
      word(p, info.source_y);
      word(p, info.source_width);
      word(p, info.source_height);
      word(p, ox);
      word(p, oy);
    }
    ghostty_kitty_graphics_placement_iterator_free(it);
    p->out = NULL;
    return;
  }
  case 'H':
  case 'S': {
    GhosttySearch search;
    GhosttyString needle = {data + 1, len - 1};
    CHECK(ghostty_search_new(NULL, &search, p->t));
    CHECK(ghostty_search_set(search, GHOSTTY_SEARCH_OPT_NEEDLE, &needle));
    if (data[0] == 'H') {
      p->out = out;
      search_ranges(p, search);
      p->out = NULL;
      ghostty_search_free(search);
      return;
    }
    CHECK(ghostty_search_run(search));
    size_t count;
    CHECK(ghostty_search_get(search, GHOSTTY_SEARCH_DATA_TOTAL_MATCHES, &count));
    ghostty_search_free(search);
    n = (size_t)snprintf((char *)buf, sizeof buf, "%zu", count);
    break;
  }
  case 'a': {
    if (len != 1 && len != 5)
      abort();
    for (int i = 0; i < 2; ++i) {
      if (len == 5) {
        GhosttyPoint point = {.tag = GHOSTTY_POINT_TAG_SCREEN,
                              .value.coordinate = {data[1 + 2*i], data[2 + 2*i]}};
        if (p->anchors[i])
          CHECK(ghostty_tracked_grid_ref_set(p->anchors[i], p->t, point));
        else
          CHECK(ghostty_terminal_grid_ref_track(p->t, point, &p->anchors[i]));
      }
      if (!p->anchors[i] || !ghostty_tracked_grid_ref_has_value(p->anchors[i]))
        return;
    }
    p->out = out;
    for (int i = 0; i < 2; ++i) {
      GhosttyPointCoordinate direct, snapshot;
      GhosttyGridRef ref;
      CHECK(ghostty_tracked_grid_ref_point(p->anchors[i], GHOSTTY_POINT_TAG_SCREEN, &direct));
      CHECK(ghostty_tracked_grid_ref_snapshot(p->anchors[i], &ref));
      CHECK(ghostty_terminal_point_from_grid_ref(p->t, &ref, GHOSTTY_POINT_TAG_SCREEN, &snapshot));
      if (direct.x != snapshot.x || direct.y != snapshot.y)
        abort();
      word(p, direct.x);
      word(p, direct.y);
    }
    p->out = NULL;
    return;
  }
  case 'e':
  case 'j':
  case 'w':
  case 'g': {
    GhosttySelection selection;
    GhosttyResult result;
    if (len != 3 && len != 4 && len != 5)
      abort();
    GhosttyPoint point = {.tag = GHOSTTY_POINT_TAG_SCREEN,
                          .value.coordinate = {data[1], data[2]}};
    GhosttyGridRef ref;
    CHECK(ghostty_terminal_grid_ref(p->t, point, &ref));
    if (data[0] == 'e') {
      result = ghostty_terminal_select_output(p->t, &ref, &selection);
    } else if (data[0] == 'g') {
      if (len != 4 || data[3] < 1 || data[3] > 3)
        abort();
      result = repeated_click(p, ref, data[3], &selection);
    } else if (len == 5) {
      GhosttyTerminalSelectWordBetweenOptions opts =
          GHOSTTY_INIT_SIZED(GhosttyTerminalSelectWordBetweenOptions);
      opts.start = ref;
      point.value.coordinate = (GhosttyPointCoordinate){data[3], data[4]};
      CHECK(ghostty_terminal_grid_ref(p->t, point, &opts.end));
      result = ghostty_terminal_select_word_between(p->t, &opts, &selection);
    } else {
      GhosttyTerminalSelectWordOptions opts = GHOSTTY_INIT_SIZED(GhosttyTerminalSelectWordOptions);
      opts.ref = ref;
      result = ghostty_terminal_select_word(p->t, &opts, &selection);
      if (data[0] == 'j' && result == GHOSTTY_SUCCESS)
        result = ghostty_terminal_selection_adjust(p->t, &selection, GHOSTTY_SELECTION_ADJUST_RIGHT);
    }
    if (result == GHOSTTY_NO_VALUE)
      return;
    CHECK(result);
    p->out = out;
    selection_points(p, &selection);
    p->out = NULL;
    return;
  }
  case 'A': {
    GhosttySelection selection;
    GhosttyResult result;
    if (len == 1) {
      result = ghostty_terminal_select_all(p->t, &selection);
    } else if (len == 3) {
      GhosttyTerminalSelectLineOptions options = GHOSTTY_INIT_SIZED(GhosttyTerminalSelectLineOptions);
      GhosttyPoint point = {.tag = GHOSTTY_POINT_TAG_SCREEN,
                            .value.coordinate = {data[1], data[2]}};
      CHECK(ghostty_terminal_grid_ref(p->t, point, &options.ref));
      result = ghostty_terminal_select_line(p->t, &options, &selection);
    } else {
      abort();
    }
    if (result == GHOSTTY_NO_VALUE)
      return;
    CHECK(result);
    p->out = out;
    selection_points(p, &selection);
    p->out = NULL;
    return;
  }
  case 'O':
  case 'T': {
    if (len != (data[0] == 'T' ? 6 : 9))
      abort();
    GhosttySelection sel = {.rectangle = data[5] != 0};
    GhosttyPoint a = {.tag = GHOSTTY_POINT_TAG_VIEWPORT,
                      .value.coordinate = {data[1], data[2]}};
    GhosttyPoint b = {.tag = GHOSTTY_POINT_TAG_VIEWPORT,
                      .value.coordinate = {data[3], data[4]}};
    CHECK(ghostty_terminal_grid_ref(p->t, a, &sel.start));
    CHECK(ghostty_terminal_grid_ref(p->t, b, &sel.end));
    if (data[0] == 'O') {
      GhosttyPoint point = {.tag = GHOSTTY_POINT_TAG_VIEWPORT,
                            .value.coordinate = {data[6], data[7]}};
      GhosttySelection bounds;
      GhosttySelectionOrder order;
      bool contains, equal;
      CHECK(ghostty_terminal_selection_order(p->t, &sel, &order));
      CHECK(ghostty_terminal_selection_contains(p->t, &sel, point, &contains));
      CHECK(ghostty_terminal_selection_ordered(p->t, &sel,
            data[8] ? GHOSTTY_SELECTION_ORDER_REVERSE : GHOSTTY_SELECTION_ORDER_FORWARD,
            &bounds));
      CHECK(ghostty_terminal_selection_equal(p->t, &sel, &bounds, &equal));
      buf[n++] = order;
      buf[n++] = contains;
      buf[n++] = equal;
      for (int i = 0; i < 2; ++i) {
        GhosttyPointCoordinate pt;
        CHECK(ghostty_terminal_point_from_grid_ref(p->t,
              i ? &bounds.end : &bounds.start, GHOSTTY_POINT_TAG_VIEWPORT, &pt));
        buf[n++] = pt.x;
        buf[n++] = pt.y;
      }
      break;
    }
    GhosttyFormatter formatter;
    bool unwrap = !sel.rectangle;
    CHECK(ghostty_formatter_terminal_new(NULL, &formatter, p->t));
    CHECK(ghostty_formatter_set(formatter, GHOSTTY_FORMATTER_OPT_UNWRAP, &unwrap));
    CHECK(ghostty_formatter_set(formatter, GHOSTTY_FORMATTER_OPT_SELECTION, &sel));
    CHECK(ghostty_formatter_format_buf(formatter, buf, sizeof buf, &n));
    bool actual;
    CHECK(ghostty_formatter_get(formatter, GHOSTTY_FORMATTER_OPT_UNWRAP, &actual));
    if (actual != unwrap)
      abort();
    uint8_t *copy;
    size_t length;
    CHECK(ghostty_formatter_format_alloc(formatter, NULL, &copy, &length));
    if (length != n || (n && memcmp(copy, buf, n)))
      abort();
    ghostty_free(NULL, copy, length);
    GhosttyString remaining = {buf, n};
    GhosttyWriter writer = {.write = compare_chunk, .userdata = &remaining};
    CHECK(ghostty_formatter_format(formatter, writer));
    if (remaining.len)
      abort();
    ghostty_formatter_free(formatter);
    break;
  }
  case 'L': {
    if (len != 3)
      abort();
    GhosttyPoint pt = {.tag = GHOSTTY_POINT_TAG_VIEWPORT,
                       .value.coordinate = {data[1], data[2]}};
    GhosttyGridRef ref;
    GhosttyCell cell;
    GhosttyCellSemanticContent semantic;
    bool prompt;
    CHECK(ghostty_terminal_grid_ref(p->t, pt, &ref));
    CHECK(ghostty_grid_ref_cell(&ref, &cell));
    bool styled, wrapped, continuation;
    size_t written;
    GhosttyCellData cell_keys[] = {GHOSTTY_CELL_DATA_SEMANTIC_CONTENT,
                                   GHOSTTY_CELL_DATA_HAS_STYLING};
    void *cell_values[] = {&semantic, &styled};
    CHECK(ghostty_cell_get_multi(cell, 2, cell_keys, cell_values, &written));
    if (written != 2)
      abort();
    GhosttyStyle style;
    ghostty_style_default(&style);
    if (styled)
      CHECK(ghostty_grid_ref_style(&ref, &style));
    GhosttyRow row;
    CHECK(ghostty_grid_ref_row(&ref, &row));
    GhosttyRowData row_keys[] = {GHOSTTY_ROW_DATA_WRAP, GHOSTTY_ROW_DATA_WRAP_CONTINUATION};
    void *row_values[] = {&wrapped, &continuation};
    CHECK(ghostty_row_get_multi(row, 2, row_keys, row_values, &written));
    if (written != 2)
      abort();
    CHECK(ghostty_terminal_get(p->t, GHOSTTY_TERMINAL_DATA_CURSOR_AT_PROMPT, &prompt));
    buf[0] = semantic;
    buf[1] = prompt;
    buf[2] = ghostty_style_is_default(&style);
    buf[3] = wrapped;
    buf[4] = data[2] && continuation;
    CHECK(ghostty_grid_ref_hyperlink_uri(&ref, buf + 5, sizeof buf - 5, &n));
    n += 5;
    break;
  }
  case 'Y': {
    if (len < 2)
      abort();
    GhosttyString text = {data + 2, len - 2};
    GhosttyString mime = {(const uint8_t *)"text/plain", 10};
    GhosttyPaste paste = {
        .size = sizeof paste,
        .source = GHOSTTY_PASTE_SOURCE_TEXT,
        .mimes = &mime,
        .mimes_len = 1,
        .reader = {.read = read_text, .userdata = &text},
        .allow_unsafe = data[1] != 0,
    };
    bool pasted = false;
    p->out = out;
    GhosttyResult result = ghostty_terminal_paste(p->t, &paste, &pasted);
    p->out = NULL;
    if (result != GHOSTTY_REJECTED)
      CHECK(result);
    // Append the outcome after the ordered PTY callbacks.
    buf[0] = ghostty_paste_is_safe((const char *)text.ptr, text.len);
    buf[1] = result == GHOSTTY_REJECTED;
    buf[2] = result == GHOSTTY_SUCCESS && pasted;
    n = 3;
    break;
  }
  case 'P': {
    char text[4096];
    memcpy(text, data + 1, len - 1);
    CHECK(ghostty_paste_encode(text, len - 1,
                               mode(p, GHOSTTY_MODE_BRACKETED_PASTE), buf,
                               sizeof buf, &n));
    break;
  }
  case 'F':
    if (len != 2)
      abort();
    if (mode(p, GHOSTTY_MODE_FOCUS_EVENT))
      CHECK(ghostty_focus_encode(data[1] ? GHOSTTY_FOCUS_GAINED
                                         : GHOSTTY_FOCUS_LOST,
                                 buf, sizeof buf, &n));
    break;
  case 'k':
  case 'K': {
    if (len < 10)
      abort();
    GhosttyKeyEncoder encoder;
    GhosttyKeyEvent event;
    CHECK(ghostty_key_encoder_new(NULL, &encoder));
    CHECK(ghostty_key_encoder_set_from_terminal(encoder, p->t));
    if (data[0] == 'k') {
      bool cursor = !mode(p, GHOSTTY_MODE_CURSOR_KEYS);
      CHECK(ghostty_key_encoder_set(encoder, GHOSTTY_KEY_ENCODER_OPT_CURSOR_KEY_APPLICATION, &cursor));
    }
    CHECK(ghostty_key_event_new(NULL, &event));
    CHECK(ghostty_key_event_set_key(event, data[1]));
    CHECK(ghostty_key_event_set_action(event, data[2]));
    CHECK(ghostty_key_event_set_mods(event, data[3]));
    CHECK(ghostty_key_event_set_consumed_mods(event, data[4]));
    CHECK(ghostty_key_event_set_composing(event, data[5]));
    uint32_t cp;
    memcpy(&cp, data + 6, 4);
    CHECK(ghostty_key_event_set_unshifted_codepoint(event, cp));
    CHECK(ghostty_key_event_set_utf8(event,
                                     (GhosttyString){data + 10, len - 10}));
    GhosttyString text = ghostty_key_event_get_utf8(event);
    if (ghostty_key_event_get_key(event) != data[1] ||
        ghostty_key_event_get_action(event) != data[2] ||
        ghostty_key_event_get_mods(event) != data[3] ||
        ghostty_key_event_get_consumed_mods(event) != data[4] ||
        ghostty_key_event_get_composing(event) != (data[5] != 0) ||
        ghostty_key_event_get_unshifted_codepoint(event) != cp ||
        text.len != len - 10 ||
        (text.len && memcmp(text.ptr, data + 10, text.len)))
      abort();
    CHECK(ghostty_key_encoder_encode(encoder, event, buf, sizeof buf, &n));
    ghostty_key_event_free(event);
    ghostty_key_encoder_free(encoder);
    break;
  }
  case 'm':
    if (p->mouse)
      CHECK(ghostty_mouse_encoder_reset(p->mouse));
    break;
  case 'M': {
    if (len != 13)
      abort();
    const bool held = data[4];
    // Both set_from_terminal and setting size reset the last reported cell.
    // Refresh once per output checkpoint so consecutive moves can coalesce.
    if (!p->mouse || p->refresh_mouse) {
      if (!p->mouse)
        CHECK(ghostty_mouse_encoder_new(NULL, &p->mouse));
      CHECK(ghostty_mouse_encoder_set_from_terminal(p->mouse, p->t));
      const bool track = true;
      GhosttyMouseEncoderSize size = {
          .size = sizeof size,
          .cell_width = p->size.cell_width,
          .cell_height = p->size.cell_height,
          .screen_width = p->size.columns * p->size.cell_width,
          .screen_height = p->size.rows * p->size.cell_height,
      };
      CHECK(ghostty_mouse_encoder_set(p->mouse, GHOSTTY_MOUSE_ENCODER_OPT_SIZE,
                                      &size));
      CHECK(ghostty_mouse_encoder_set(
          p->mouse, GHOSTTY_MOUSE_ENCODER_OPT_TRACK_LAST_CELL, &track));
      p->refresh_mouse = false;
    }
    CHECK(ghostty_mouse_encoder_set(
        p->mouse, GHOSTTY_MOUSE_ENCODER_OPT_ANY_BUTTON_PRESSED, &held));
    if (!p->pointer)
      CHECK(ghostty_mouse_event_new(NULL, &p->pointer));
    GhosttyMouseEvent event = p->pointer;
    CHECK(ghostty_mouse_event_set_action(event, data[1]));
    if (data[2])
      CHECK(ghostty_mouse_event_set_button(event, data[2]));
    else
      CHECK(ghostty_mouse_event_clear_button(event));
    CHECK(ghostty_mouse_event_set_mods(event, data[3]));
    int32_t x, y;
    memcpy(&x, data + 5, 4);
    memcpy(&y, data + 9, 4);
    CHECK(
        ghostty_mouse_event_set_position(event, (GhosttyMousePosition){x, y}));
    GhosttyMouseButton button;
    GhosttyResult got = ghostty_mouse_event_get_button(event, &button);
    GhosttyMousePosition pos = ghostty_mouse_event_get_position(event);
    if ((data[2] ? (got != GHOSTTY_SUCCESS || button != data[2])
                 : got != GHOSTTY_NO_VALUE) ||
        ghostty_mouse_event_get_mods(event) != data[3] ||
        ghostty_mouse_event_get_action(event) != data[1] ||
        pos.x != (float)x || pos.y != (float)y)
      abort();
    CHECK(ghostty_mouse_encoder_encode(p->mouse, event, buf, sizeof buf, &n));
    break;
  }
  default:
    abort();
  }
  append_bytes(out, buf, n);
}
