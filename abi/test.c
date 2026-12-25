#include <ratty.h>
#include <assert.h>
#include <limits.h>
#include <stdio.h>
#include <string.h>

#define OK(expr) assert((expr) == RATTY_OK)
#define DATA(s) (const uint8_t *)(s), sizeof(s) - 1
#define MATCH(b, s) assert((b).len == sizeof(s) - 1 && !memcmp((b).data, s, sizeof(s) - 1))

_Static_assert(sizeof(RattyBytes) == 16, "v1 slice");
_Static_assert(sizeof(RattyState) == 64 && offsetof(RattyState, images) == 24, "v1 state");
_Static_assert(sizeof(RattyCell) == 40 && offsetof(RattyCell, wrapped) == 32, "v1 cell");

static void feed(Ratty *t, const char *s) {
    size_t n;
    OK(ratty_v1_feed(t, (const uint8_t *)s, strlen(s), &n));
    assert(n == strlen(s));
}

static void migrate(unsigned version) {
    char path[64];
    snprintf(path, sizeof path, "tests/fixtures/terminal-v%u.bin", version);
    FILE *f = fopen(path, "rb");
    assert(f);
    uint8_t data[2048];
    size_t n = fread(data, 1, sizeof data, f);
    assert(feof(f) && n > 10);
    fclose(f);
    Ratty *t = NULL;
    RattyState state;
    RattyBytes b;
    OK(ratty_v1_restore(data, n, &t));
    OK(ratty_v1_state(t, &state));
    assert(state.snapshot_version == version);
    assert(ratty_v1_snapshot(t, version - 1, 4096, &b) == RATTY_VERSION);
    assert(ratty_v1_snapshot(t, version, n - 1, &b) == RATTY_LIMIT);
    OK(ratty_v1_snapshot(t, version, n, &b));
    assert(n == b.len && !memcmp(data, b.data, n));
    if (version == 6) {
        feed(t, "b");
        OK(ratty_v1_text(t, &b));
        MATCH(b, "ab\nbb");
        OK(ratty_v1_state(t, &state));
        assert(state.snapshot_version == 1);
    } else {
        feed(t, "\x95\x8c");
        OK(ratty_v1_text(t, &b));
        // The Sixel in v3 advanced the cursor before the partial scalar.
        if (version == 3)
            MATCH(b, "\n ab界");
        else
            MATCH(b, "ab界\n");
        OK(ratty_v1_events(t, &b));
        const char *tail = version == 3 ? "\0\6\6\0\0\0\x1b[2;4R" : "\0\6\6\0\0\0\x1b[1;3R";
        assert(b.len >= 12 && !memcmp(b.data + b.len - 12, tail, 12));
    }
    if (version == 4) {
        uint8_t changed = 0;
        OK(ratty_v1_tick(t, 10, &changed));
        assert(changed);
        OK(ratty_v1_tick(t, 10, &changed));
        assert(!changed);
    }
    data[8] = 7;
    Ratty *old = t;
    assert(ratty_v1_restore(data, n, &t) == RATTY_VERSION && old == t);
    ratty_v1_free(t);
}

int main(void) {
    assert(ratty_abi_version() == RATTY_ABI_VERSION && ratty_v1_reader_version() == 6);
    for (unsigned v = 1; v <= 6; ++v)
        migrate(v);
    Ratty *t = NULL;
    RattyBytes b;
    RattyState s;
    RattyCell c;
    uint8_t flag;
    size_t n = 17;
    assert(ratty_v1_state(NULL, &s) == RATTY_INVALID);
    assert(ratty_v1_new(0, 1, 1, &t) == RATTY_INVALID && !t);
    assert(ratty_v1_new(1, 1, 1, NULL) == RATTY_INVALID);
    assert(ratty_v1_restore(NULL, 0, &t) == RATTY_INVALID);
    OK(ratty_v1_new(8, 2, 2, &t));
    assert(ratty_v1_feed(t, NULL, 1, &n) == RATTY_INVALID && n == 17);
    OK(ratty_v1_feed(t, NULL, 0, &n));
    assert(n == 0);
    OK(ratty_v1_dirty_rows(t, &b));
    MATCH(b, "\0\0\1\0");
    OK(ratty_v1_dirty_rows(t, &b));
    assert(!b.len);
    feed(t, "A\r\n\x1b[1;31;48;2;1;2;3m界\r\nB");
    OK(ratty_v1_cell(t, 0, -1, &c));
    MATCH(c.text, "A");
    OK(ratty_v1_cell(t, 0, 0, &c));
    MATCH(c.text, "界");
    assert(c.flags == 1 && c.fg == 1 && c.bg == 0x1010203 && c.kind == RATTY_WIDE);
    OK(ratty_v1_cell(t, 1, 0, &c));
    assert(c.kind == RATTY_TAIL && c.text.len == 0);
    assert(ratty_v1_cell(t, 8, 0, &c) == RATTY_INVALID);
    assert(ratty_v1_cell(t, 0, 2, &c) == RATTY_INVALID);
    assert(ratty_v1_cell(t, 0, INT_MIN, &c) == RATTY_INVALID);
    assert(ratty_v1_resize(t, 0, 3, 8, 16) == RATTY_RESIZE_REJECTED);
    OK(ratty_v1_state(t, &s));
    assert(s.cols == 8 && s.rows == 2 && s.history == 1 && s.x == 1 && s.y == 1);
    OK(ratty_v1_resize(t, 10, 4, 8, 16));
    feed(t, "\x1b[?1;1004;1000;1006;2004h");
    OK(ratty_v1_focus(t, 1, &b));
    MATCH(b, "\x1b[I");
    OK(ratty_v1_paste_check(t, DATA("\x1b[201~"), &flag));
    assert(flag);
    OK(ratty_v1_paste(t, DATA("a\nb"), &b));
    MATCH(b, "\x1b[200~a\nb\x1b[201~");
    OK(ratty_v1_key(t, 78, 1, 0, 0, 0, 0, NULL, 0, &b));
    MATCH(b, "\x1bOA");
    assert(ratty_v1_key(t, 1, 1, 0, 0, 0, 0, DATA("\xff"), &b) == RATTY_INVALID);
    assert(ratty_v1_key(t, 1, 1, 0, 0, 0, 0xd800, NULL, 0, &b) == RATTY_INVALID);
    OK(ratty_v1_mouse(t, 0, 1, 0, 1, 8, 16, &b));
    MATCH(b, "\x1b[<0;2;2M");
    assert(ratty_v1_mouse(t, 3, 1, 0, 1, 8, 16, &b) == RATTY_INVALID);
    OK(ratty_v1_events(t, &b));
    uint8_t bells[300];
    memset(bells, 7, sizeof bells);
    OK(ratty_v1_feed(t, bells, sizeof bells, &n));
    assert(n == 256);
    assert(ratty_v1_events(t, NULL) == RATTY_INVALID);
    OK(ratty_v1_events(t, &b));
    assert(b.len == 256 && !memcmp(b.data, (uint8_t[256]){0}, 256));
    OK(ratty_v1_feed(t, bells + n, sizeof bells - n, &n));
    assert(n == 44);
    OK(ratty_v1_events(t, &b));
    assert(b.len == n);
    OK(ratty_v1_image_limit(t, 4096));
    feed(t, "\x1b[H\x1b_Ga=T,i=7,f=24,s=1,v=1,c=1,r=1,C=1;/wAA\x1b\\");
    OK(ratty_v1_state(t, &s));
    assert(s.decoded_bytes == 4 && s.images == 1 && s.frames == 1 && s.placements == 1);
    OK(ratty_v1_tick(t, 100, &flag));
    assert(!flag);
    OK(ratty_v1_paint(t, 1, 1, &b));
    MATCH(b, "\xff\0\0\xff");
    assert(ratty_v1_paint(t, UINT_MAX, 1, &b) == RATTY_LIMIT);
    RattyFrame frame;
    assert(sizeof frame == 40 && offsetof(RattyFrame, stride) == 32);
    assert(ratty_v1_repaint(t, 8, 16, 4, 2, &frame) == RATTY_INVALID);
    OK(ratty_v1_repaint(t, 80, 64, -2, 2, &frame));
    assert(frame.count == 1 && frame.stride == 320 && frame.pixels.len == 20480);
    assert(frame.damage[0].width == 80 && frame.damage[0].height == 64);
    assert(!memcmp(frame.pixels.data, "\xff\0\0\xff", 4));
    assert(ratty_v1_repaint(t, UINT_MAX, 64, -2, 2, &frame) == RATTY_LIMIT);
    OK(ratty_v1_repaint(t, 80, 64, -2, 2, &frame));
    assert(!frame.count);
    OK(ratty_v1_repaint(t, 80, 64, 1, 2, &frame));
    assert(frame.count == 1 && frame.damage[0].width == 8 && frame.damage[0].height == 16);
    assert(frame.pixels.data[3] == 0);
    OK(ratty_v1_drop_surface(t));
    OK(ratty_v1_repaint(t, 80, 64, -2, 2, &frame));
    assert(frame.count == 1 && frame.damage[0].width == 80 && frame.pixels.data[3] == 255);
    OK(ratty_v1_repaint(t, 1, 1, -2, 2, &frame));
    assert(frame.count == 1 && frame.pixels.len == 4);
    MATCH(frame.pixels, "\xff\0\0\xff");
    ratty_v1_free(t);
    ratty_v1_free(NULL);
    puts("C ABI v1 and legacy snapshots passed");
}
