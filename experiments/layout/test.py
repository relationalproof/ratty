"""Load the native library and check the C calling convention on each host."""
import ctypes
from pathlib import Path
import random
import sys
import unittest


class Layout(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        library = {"linux": "libratty_layout.so", "win32": "ratty_layout.dll",
                   "darwin": "libratty_layout.dylib"}[sys.platform]
        cls.lib = ctypes.CDLL(str(Path("build/cross", library).resolve()))

    def check(self, name, bits, arity, expected, result_type=None, *, boundaries=()):
        scalar = getattr(ctypes, f"c_uint{bits}")
        function = getattr(self.lib, "ratty_layout_" + name)
        function.argtypes = [scalar] * arity
        function.restype = result_type or scalar
        top = (1 << bits) - 1
        edges = [0, 1, 2, 3, 4, top // 2, top // 2 + 1, top - 1, top, *boundaries]
        rng = random.Random(7501)
        for i in range(8192):
            if i < len(edges) ** arity:
                args = tuple(edges[i // len(edges) ** j % len(edges)] for j in range(arity))
            else:
                args = tuple(rng.getrandbits(bits) for _ in range(arity))
            self.assertEqual(function(*args), expected(*args), (name, args))

    def test_grid(self):
        self.check("clamp_cursor", 16, 2, lambda x, cols: max(0, min(x, cols - 1)))
        self.check("reflow_span", 16, 2, min)
        self.check("height_boundary", 32, 3, lambda n, kept, rows: n + max(0, kept - rows),
                   ctypes.c_uint64)
        self.check("spare_slots", 64, 3, lambda cap, n, used: max(0, cap - n - used))
        self.check("reflow_advance", 16, 3, lambda start, n, end: min(end, start + n))
        self.check("damage_span", 16, 2, lambda rows, base: min(64, max(0, rows - base)))
        self.check("placement_end", 32, 2, lambda pixels, offset: min(0xffffffff, pixels + offset))
        self.check("reflow_top", 64, 2, lambda total, height: max(0, total - height))
        self.check("reflow_skip", 64, 2, lambda top, first: max(0, top - first - 1))
        self.check("damage_shift", 16, 1, lambda bit: max(0, 63 - bit))
        self.check("snapshot_supported", 16, 2, lambda version, ceiling: 0 < version <= ceiling,
                   ctypes.c_bool)
        self.check("snapshot_fits", 64, 3, lambda used, size, cap: used + 4 + size <= cap,
                   ctypes.c_bool)
        self.check("history_fits", 64, 3, lambda lines, rows, capacity: lines + rows <= capacity,
                   ctypes.c_bool)
        self.check("pool_reuse", 64, 3, lambda ready, present, target: min(ready, max(0, target - present)))
        self.check("reflow_capacity", 64, 3, lambda n, history, rows: min(n, history + rows))
        self.check("reflow_floor", 64, 3, max)
        self.check("snapshot_limit", 64, 1, lambda n: min(n, 128 << 20))
        self.check("snapshot_margins", 16, 3, lambda top, bottom, rows: top <= bottom < rows,
                   ctypes.c_bool)
        self.check("snapshot_frame", 64, 2, lambda i, n: i < n <= 1024,
                   ctypes.c_bool)
        self.check("queue_fits", 64, 2, lambda used, added: used + added <= 256,
                   ctypes.c_bool)
        self.check("repeat_source", 16, 2, lambda x, pending: x + bool(pending), ctypes.c_uint32)
        self.check("restore_wrap", 16, 3, lambda x, cols, pending: bool(pending) and x + 1 == cols,
                   ctypes.c_bool)
        self.check("triple_scalar", 32, 1, lambda cp: 0x800 <= cp < 0xd800 or 0xe000 <= cp <= 0xffff,
                   ctypes.c_bool)
        self.check("hangul_index", 32, 1, lambda cp: cp - 0xabff if 0xac00 <= cp <= 0xd7a3 else 0)
        self.check("repeat_scalar", 32, 1, lambda cp: 32 <= cp < 127 or 160 <= cp < 0xd800 or 0xe000 <= cp <= 0x10ffff,
                   ctypes.c_bool)
        self.check("snapshot_field", 64, 3, lambda n, limit, unread: n <= min(limit, unread),
                   ctypes.c_bool)
        self.check("snapshot_footer", 64, 2, lambda body, limit: body + 8 <= limit,
                   ctypes.c_bool)
        self.check("snapshot_columns", 16, 3, lambda a, b, cols: a <= b < cols and (cols == 1 or a != b),
                   ctypes.c_bool)
        self.check("snapshot_style", 16, 2, lambda flags, line: flags < 512 and line <= 5,
                   ctypes.c_bool)
        self.check("reflow_free", 16, 2, lambda cols, x: max(0, cols - x))
        self.check("reflow_inline", 16, 3, lambda x, end, cols: x == 0 and end <= cols,
                   ctypes.c_bool)
        self.check("reflow_target", 32, 2, lambda row, spare: row + spare + 1, ctypes.c_uint64)
        self.check("legacy_mouse", 16, 2, lambda x, y: max(x, y) < 224,
                   ctypes.c_bool)
        self.check("mouse_offset", 16, 1, lambda v: v + 32, ctypes.c_uint32)
        self.check("mouse_button", 16, 1, lambda n: [255, 0, 2, 1, 64, 65, 66, 67, 128, 129][n] if n < 10 else 255)
        self.check("frame_insert", 64, 2, lambda n, count: min(n - 1, count) if n else count)
        self.check("frame_delete", 64, 2, lambda n, count: max(0, min(n, count) - 1))
        self.check("frame_inside", 32, 3, lambda x, w, b: w <= max(0, b - x),
                   ctypes.c_bool)
        self.check("frame_overlap", 32, 3, lambda a, b, w: abs(a - b) < w,
                   ctypes.c_bool)
        self.check("frame_gap", 32, 1, lambda n: max(0, ctypes.c_int32(n).value))
        self.check("next_nonzero", 32, 1, lambda n: ((n + 1) & 0xffffffff) or 1)
        self.check("automatic_start", 32, 1, lambda n: max(n, 0x7fffffff))
        self.check("image_lines", 32, 3, lambda n, w, limit: min(max(n - 1, 0) + bool(w), limit))
        self.check("frame_storage", 64, 3, lambda n, size, free: n < 1024 and size <= free,
                   ctypes.c_bool)
        self.check("selection_columns", 16, 3, lambda a, b, cols: max(a, b) < cols,
                   ctypes.c_bool)
        self.check("selection_step", 64, 2, lambda i, t: i + (i < t) - (i > t))
        self.check("playback_state", 32, 1, lambda s: s in (1, 2, 3),
                   ctypes.c_bool)
        self.check("keyboard_mask", 16, 1, lambda n: n < 32,
                   ctypes.c_bool)
        self.check("physical_ascii", 16, 1, lambda k: k + 42 if 6 <= k <= 15 else k + 77 if 20 <= k <= 45 else 0)
        self.check("keypad_digit", 16, 1, lambda k: 48 + k - 80 if 80 <= k <= 89 else 0)
        self.check("kitty_number", 16, 1, lambda k: 57376 + k - 133 if 133 <= k <= 145 else 57399 + k - 80 if 80 <= k <= 89 else 0)
        self.check("control_digit", 16, 1, lambda b: b - 51 + 27 if 51 <= b <= 55 else 0)
        self.check("kitty_alternate", 32, 1, lambda c: c >= 32 and c != 127,
                   ctypes.c_bool)
        self.check("tracking_mode", 16, 1, lambda m: m in (0, 9, 1000, 1002, 1003),
                   ctypes.c_bool)
        self.check("mouse_format", 16, 1, lambda m: m in (0, 1005, 1006, 1015, 1016),
                   ctypes.c_bool)
        self.check("cursor_shape", 16, 1, lambda s: 1 <= s <= 6,
                   ctypes.c_bool)
        self.check("snapshot_body", 64, 1, lambda n: n - 8 if n >= 18 else 0)
        self.check("image_limit", 64, 2, lambda n, cap: 0 < n <= cap,
                   ctypes.c_bool)
        self.check("report_axis", 16, 2, lambda x, base: max(0, x - base) + 1, ctypes.c_uint32)
        self.check("move_up", 16, 3, lambda y, top, n: max(top if y >= top else 0, y - n))
        self.check("move_forward", 16, 3, lambda x, n, edge: min(x + n, edge))
        self.check("origin_position", 16, 3, lambda n, base, edge: min(base + max(n - 1, 0), edge))
        self.check("left_step", 16, 3, lambda x, home, n: min(max(0, x - home), n))
        self.check("margin_pair", 16, 3, lambda a, b, size: 0 < a < b <= size,
                   ctypes.c_bool)
        self.check("inside_margin", 16, 3, lambda x, a, b: a <= x <= b,
                   ctypes.c_bool)
        self.check("edit_end", 16, 3, lambda x, n, edge: min(x + n, edge + 1), ctypes.c_uint32)
        self.check("down_limit", 16, 3, lambda y, bottom, edge: bottom if y <= bottom else edge)
        self.check("bitmap_shape", 32, 2, lambda w, h: 1 <= w <= 16384 and 1 <= h <= 16384,
                   ctypes.c_bool)
        self.check("bitmap_budget", 64, 2, lambda n, cap: n <= min(cap, 1 << 26),
                   ctypes.c_bool)
        self.check("raw_channels", 16, 1, lambda n: n in (3, 4),
                   ctypes.c_bool)
        self.check("cell_metric", 32, 1, lambda n: max(1, min(n, 65535)))
        self.check("crop_offset", 32, 2, min)
        self.check("png_chunk", 64, 2, lambda n, remaining: n + 12 <= remaining,
                   ctypes.c_bool)
        self.check("png_methods", 16, 3, lambda c, f, i: c == f == 0 and i < 2,
                   ctypes.c_bool)
        self.check("png_palette", 64, 2, lambda k, n: k not in (0, 4) and 1 <= n <= 768,
                   ctypes.c_bool)
        self.check("png_pass", 32, 2, lambda n, start: max(0, n - start))
        self.check("png_components", 16, 2, lambda k, d: {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}.get(k, 0) if d in (8, 16) and (k, d) != (3, 16) else int(k in (0, 3) and d in (1, 2, 4)))
        self.check("png_alpha", 64, 3, lambda k, n, e: (k, n) in ((0, 2), (2, 6)) or (k == 3 and 0 < n <= e),
                   ctypes.c_bool)
        self.check("sixel_color", 32, 2, lambda m, x: x <= {1: 360, 2: 100}.get(m, -1),
                   ctypes.c_bool)
        self.check("sixel_values", 32, 2, lambda a, b: max(a, b) <= 100,
                   ctypes.c_bool)
        self.check("sixel_repeat", 32, 1, lambda n: max(n, 1))
        self.check("sixel_aspect", 32, 1, lambda m: {2: 5, 3: 3, 4: 3, 7: 1, 8: 1, 9: 1}.get(m, 2))
        self.check("sixel_run", 64, 2, lambda x, n: x <= 16384 and n <= 1 << 26,
                   ctypes.c_bool)
        self.check("sixel_dots", 16, 1, lambda n: n - 63 if 63 <= n <= 126 else 64)
        self.check("kitty_format", 32, 1, lambda f: {0: 32, 24: 24, 32: 32, 100: 100}.get(f, 0))
        self.check("image_eviction", 64, 3, lambda n, limit, count: n > limit or count >= 1024,
                   ctypes.c_bool)
        self.check("transfer_slice", 64, 3, lambda x, n, end: x + n <= end,
                   ctypes.c_bool)
        self.check("command_key", 16, 1, lambda k: chr(k).isascii() and chr(k).isalpha(),
                   ctypes.c_bool)
        self.check("signed_key", 16, 1, lambda k: chr(k) in "zHV",
                   ctypes.c_bool)
        self.check("literal_key", 64, 2, lambda k, n: n == 1 and k in (97, 111, 100, 116),
                   ctypes.c_bool)
        self.check("bank_images", 16, 1, lambda n: n <= 1024,
                   ctypes.c_bool)
        self.check("bank_placements", 64, 1, lambda n: n <= 4096,
                   ctypes.c_bool)
        self.check("automatic_parent", 32, 2, lambda p, q: p > 0 and q == 0,
                   ctypes.c_bool)
        self.check("parent_key", 32, 3, lambda i, p, q: i == 0 or (p > 0 and q == 0),
                   ctypes.c_bool)
        self.check("compact_cell", 32, 2, lambda k, cp: k == 0 or (k == 1 and cp > 0) or (k == 2 and cp == 0),
                   ctypes.c_bool)
        self.check("padding_column", 16, 2, lambda x, n: x + 1 == n,
                   ctypes.c_bool)
        self.check("semantic_anchor", 16, 1, lambda a: a in (0, 1, 2, 3, 5, 6, 7),
                   ctypes.c_bool)
        self.check("dedicated_mode", 16, 1, lambda m: m in (6, 7, 25),
                   ctypes.c_bool)
        self.check("sgr_group", 16, 1, lambda n: n in (4, 38, 48, 58),
                   ctypes.c_bool)
        self.check("underline_variant", 16, 1, lambda n: n if n < 6 else 1)
        self.check("indexed_color", 16, 1, lambda i: i < 256,
                   ctypes.c_bool)
        self.check("rgb_color", 16, 3, lambda r, g, b: max(r, g, b) < 256,
                   ctypes.c_bool)
        self.check("ansi_palette", 16, 1, lambda n: n % 10 + 8 * (n >= 90) if n // 10 in (3, 4, 9, 10) and n % 10 < 8 else 16)
        self.check("transfer_budget", 64, 2, lambda s, n: s + n <= 1 << 26,
                   ctypes.c_bool)
        self.check("transfer_kind", 16, 1, lambda a: 2 if a == 102 else int(a in (84, 116)))
        self.check("animation_action", 32, 2, lambda a, d: a in (97, 99, 102) or (a == 100 and d in (70, 102)),
                   ctypes.c_bool)
        self.check("image_ids", 32, 2, lambda i, n: min(i, n) == 0,
                   ctypes.c_bool)
        self.check("keypad_suffix", 16, 1, lambda k: 112 + k - 80 if 80 <= k <= 89 else 0)
        self.check("function_suffix", 16, 1, lambda k: k - 121 + 80 if 121 <= k <= 124 else 0)
        self.check("simple_key", 16, 1, lambda k: {53: 127, 58: 13, 64: 9}.get(k, 0))
        self.check("control_null", 16, 1, lambda c: chr(c) in " 2@",
                   ctypes.c_bool)
        self.check("control_delete", 16, 1, lambda c: chr(c) in "8?",
                   ctypes.c_bool)
        self.check("control_letter", 16, 1, lambda c: 97 <= c <= 122 and chr(c) not in "im",
                   ctypes.c_bool)
        self.check("kitty_operator", 16, 1, lambda k: {95: 57409, 96: 57410, 104: 57411, 107: 57412, 90: 57413, 97: 57414, 98: 57415, 108: 57416}.get(k, 0))
        self.check("kitty_modifier", 16, 1, lambda k: {61: 57441, 62: 57447, 56: 57442, 57: 57448, 51: 57443, 52: 57449, 59: 57444, 60: 57450}.get(k, 0))
        self.check("mouse_sgr", 16, 1, lambda f: f in (1006, 1016),
                   ctypes.c_bool)
        self.check("x10_button", 16, 1, lambda b: b in (1, 2, 3),
                   ctypes.c_bool)
        self.check("pixel_divisor", 32, 1, lambda p: p or 1)
        self.check("paste_newline", 16, 1, lambda c: c in (10, 13),
                   ctypes.c_bool)
        self.check("zero_edit", 16, 1, lambda c: chr(c) in "PLMST",
                   ctypes.c_bool)
        self.check("clipboard_selector", 64, 1, lambda n: n < 2,
                   ctypes.c_bool)
        self.check("clipboard_packet", 64, 1, lambda n: n + 5 <= 4096,
                   ctypes.c_bool)
        self.check("mime_length", 64, 1, lambda n: 0 < n <= 256,
                   ctypes.c_bool)
        self.check("grant_length", 64, 1, lambda n: 0 < n <= 128,
                   ctypes.c_bool)
        self.check("clipboard_slot", 64, 1, lambda n: n + 1 <= 64,
                   ctypes.c_bool)
        self.check("clipboard_limit", 64, 1, lambda n: min(n, 1 << 26))
        self.check("listing_space", 64, 2, lambda u, n: u + n + 2 <= 4096,
                   ctypes.c_bool)
        self.check("ansi_mode", 16, 1, lambda c: c in (2, 4, 12, 20),
                   ctypes.c_bool)
        self.check("fixed_reset", 16, 1, lambda c: c in (1, 5, 7),
                   ctypes.c_bool)
        self.check("private_default", 16, 1, lambda c: c in (7, 25, 1007, 1035, 1036, 2027),
                   ctypes.c_bool)
        self.check("tracking_selector", 16, 1, lambda c: c in (9, 1000, 1002, 1003),
                   ctypes.c_bool)
        self.check("format_selector", 16, 1, lambda c: c in (1005, 1006, 1015, 1016),
                   ctypes.c_bool)
        self.check("single_count", 16, 1, lambda c: chr(c) in '@ABCDEFGIJKXZ`abde',
                   ctypes.c_bool)
        self.check("pair_command", 16, 1, lambda c: chr(c) in 'Hfr',
                   ctypes.c_bool)
        self.check("relative_zero", 16, 1, lambda c: chr(c) in 'ae',
                   ctypes.c_bool)
        self.check("pair_parameters", 64, 2, lambda s, t: s <= 1 + int(t != 0),
                   ctypes.c_bool)
        self.check("snapshot_base", 16, 1, lambda v: v in range(1,6),
                   ctypes.c_bool)
        self.check("primary_digit", 16, 1, lambda c: chr(c) in "0123456789",
                   ctypes.c_bool)
        self.check("control_unit", 16, 1, lambda c: chr(c) in '/_',
                   ctypes.c_bool)
        self.check("control_literal", 16, 1, lambda c: chr(c) in '019',
                   ctypes.c_bool)
        self.check("control_mask", 16, 1, lambda c: chr(c) in '\\]^',
                   ctypes.c_bool)
        self.check("pad_byte", 16, 1, lambda k: {90: 43, 107: 45, 95: 46, 96: 47, 104: 42, 97: 13}.get(k, 0))
        self.check("pad_suffix", 16, 1, lambda k: {90: 107, 107: 109, 95: 110, 96: 111, 104: 106, 97: 77}.get(k, 0))
        self.check("cursor_suffix", 16, 1, lambda k: {78: 65, 109: 65, 75: 66, 110: 66, 77: 67, 111: 67, 76: 68, 112: 68, 113: 69, 69: 70, 115: 70, 71: 72, 114: 72}.get(k, 0))
        self.check("tilde_number", 16, 1, lambda k: {72: 2, 116: 2, 68: 3, 117: 3, 74: 5, 118: 5, 73: 6, 119: 6, 70: 28, 55: 29, 123: 13}.get(k, 0))
        self.check("kitty_system", 16, 1, lambda k: {54: 57358, 149: 57359, 79: 57360, 148: 57361, 150: 57362}.get(k, 0))
        self.check("kitty_navigation", 16, 1, lambda k: {109: 57419, 110: 57420, 111: 57418, 112: 57417, 113: 57427, 114: 57423, 115: 57424, 116: 57425, 117: 57426, 118: 57421, 119: 57422}.get(k, 0))
        self.check("kitty_lock", 16, 1, lambda c: c in (54, 79),
                   ctypes.c_bool)
        self.check("legacy_byte", 16, 1, lambda k: {53: 127, 58: 13, 120: 27, 64: 9}.get(k, 0))
        self.check("punctuation_key", 16, 1, lambda k: {1: 96, 2: 92, 3: 91, 4: 93, 5: 44, 46: 45, 47: 46, 48: 39, 49: 59, 50: 47, 16: 61, 98: 61}.get(k, 0))
        self.check("backspace_mods", 16, 1, lambda c: c in (0, 2),
                   ctypes.c_bool)
        self.check("kitty_unshifted", 16, 1, lambda c: c in (55, 70),
                   ctypes.c_bool)
        self.check("prompt_break", 16, 1, lambda c: chr(c) in 'ANL',
                   ctypes.c_bool)
        self.check("prompt_start", 16, 1, lambda c: chr(c) in 'ANP',
                   ctypes.c_bool)
        self.check("prompt_input", 16, 1, lambda c: chr(c) in 'BI',
                   ctypes.c_bool)
        self.check("prompt_output", 16, 1, lambda c: chr(c) in 'CD',
                   ctypes.c_bool)
        self.check("sgr_set", 16, 1, lambda k: {1: 1, 2: 2, 3: 4, 5: 16, 7: 32, 8: 64, 9: 128, 53: 256}.get(k, 0))
        self.check("sgr_clear", 16, 1, lambda k: {22: 3, 23: 4, 25: 16, 27: 32, 28: 64, 29: 128, 55: 256}.get(k, 0))
        self.check("sgr_foreground", 16, 1, lambda c: c in range(30,38) or c in range(90,98),
                   ctypes.c_bool)
        self.check("sgr_background", 16, 1, lambda c: c in range(40,48) or c in range(100,108),
                   ctypes.c_bool)
        self.check("sgr_extended", 16, 1, lambda c: c in (38, 48, 58),
                   ctypes.c_bool)
        self.check("palette_offset", 16, 1, lambda i: i if i < 8 else i + 52 if i < 16 else 8)
        self.check("indexed_fields", 64, 2, lambda k, n: k == 5 and n >= 2,
                   ctypes.c_bool)
        self.check("rgb_fields", 64, 2, lambda k, n: k == 2 and n >= 4,
                   ctypes.c_bool)
        self.check("hex_digit", 16, 1, lambda d: ord("0123456789ABCDEF"[d]) if d < 16 else 0)
        self.check("status_length", 64, 1, lambda n: n <= 2,
                   ctypes.c_bool)
        self.check("sixel_parameter", 32, 1, lambda x: x <= 65535,
                   ctypes.c_bool)
        self.check("sixel_row", 32, 1, lambda x: x <= 16384,
                   ctypes.c_bool)
        self.check("sixel_opaque", 32, 1, lambda p: p != 1,
                   ctypes.c_bool)
        self.check("named_image", 32, 2, lambda i, n: bool(i or n),
                   ctypes.c_bool)
        self.check("kitty_reply", 32, 2, lambda q, s: q == 0 or (q == 1 and not s),
                   ctypes.c_bool)
        self.check("reply_frame", 32, 2, lambda a, f: a == 102 and f != 0,
                   ctypes.c_bool)
        self.check("raw_dimensions", 32, 2, lambda w, h: min(w, h) != 0,
                   ctypes.c_bool)
        self.check("inflated_length", 64, 1, lambda n: 0 < n <= 64 * 1024 * 1024,
                   ctypes.c_bool)
        self.check("raw_frame", 32, 2, lambda f, a: f != 100 and a == 102,
                   ctypes.c_bool)
        self.check("bitmap_action", 16, 1, lambda c: chr(c) in 'tTq',
                   ctypes.c_bool)
        self.check("image_range", 32, 3, lambda i, a, b: a <= i <= b,
                   ctypes.c_bool)
        self.check("height_growth", 64, 3, lambda a,b,h: a < b <= a+h,
                   ctypes.c_bool)
        self.check("height_shrink", 64, 3, lambda a,b,f: b < a <= b+f,
                   ctypes.c_bool)
        self.check("bottom_anchor", 32, 2, lambda r,h: r+1 == h,
                   ctypes.c_bool)
        self.check("margin_end", 16, 2, lambda v,s: v or s)
        self.check("mode_state", 16, 1, lambda on: 1 if on else 2)
        self.check("vertical_up", 16, 1, lambda c: chr(c) in 'AF',
                   ctypes.c_bool)
        self.check("vertical_down", 16, 1, lambda c: chr(c) in 'BEe',
                   ctypes.c_bool)
        self.check("absolute_row", 16, 1, lambda c: chr(c) in 'dHf',
                   ctypes.c_bool)
        self.check("edit_cells", 16, 1, lambda c: chr(c) in '@PX',
                   ctypes.c_bool)
        self.check("edit_lines", 16, 1, lambda c: chr(c) in 'LM',
                   ctypes.c_bool)
        self.check("erase_request", 16, 2, lambda c,m: c in (74,75) and m <= 2,
                   ctypes.c_bool)
        self.check("paste_space", 16, 1, lambda c: c in (0, 3, 4, 5, 8, 15, 17, 18, 19, 21, 22, 23, 26, 27, 28, 127),
                   ctypes.c_bool)
        self.check("mouse_index", 32, 1, lambda i: min(i,65535))
        self.check("legacy_function", 16, 2, lambda k,m: 121 <= k <= 124 and (k != 123 or not m),
                   ctypes.c_bool)
        self.check("shift_scalar", 32, 1, lambda c: c == 32 or 64 <= c <= 127,
                   ctypes.c_bool)
        self.check("kitty_numeric", 16, 1, lambda c: 80 <= c <= 89 or 133 <= c <= 145,
                   ctypes.c_bool)
        self.check("kitty_function", 16, 1, lambda c: c in (121, 122, 124),
                   ctypes.c_bool)
        self.check("physical_alnum", 16, 1, lambda c: 6 <= c <= 15 or 20 <= c <= 45,
                   ctypes.c_bool)
        self.check("base64_padding", 64, 2, lambda p,r: not p or p <= 2 and not r,
                   ctypes.c_bool)
        self.check("alias_length", 64, 1, lambda n: n <= 256,
                   ctypes.c_bool)
        self.check("delete_named", 16, 1, lambda c: chr(c) in 'in',
                   ctypes.c_bool)
        self.check("delete_position", 16, 1, lambda c: chr(c) in 'xypq',
                   ctypes.c_bool)
        self.check("placement_matches", 32, 2, lambda w,a: not w or w == a,
                   ctypes.c_bool)
        self.check("delete_last_frame", 64, 2, lambda f,s: f == 1 and s == 70,
                   ctypes.c_bool)
        self.check("replace_by_id", 32, 2, lambda k,n: k == 1 and not n,
                   ctypes.c_bool)
        self.check("one_more_row", 64, 2, lambda a,b: b == a + 1,
                   ctypes.c_bool)
        self.check("full_region", 16, 3, lambda t,b,r: t == 0 and b+1 == r,
                   ctypes.c_bool)
        self.check("whole_row", 16, 3, lambda a,b,c: a == 0 and b == c,
                   ctypes.c_bool)
        self.check("horizontal_forward", 16, 1, lambda c: chr(c) in 'Ca',
                   ctypes.c_bool)
        self.check("absolute_column", 16, 1, lambda c: c in (71, 96),
                   ctypes.c_bool)
        self.check("tab_command", 16, 1, lambda c: chr(c) in 'IZ',
                   ctypes.c_bool)
        self.check("mode_burst", 16, 1, lambda c: chr(c) in 'hlr',
                   ctypes.c_bool)
        self.check("dcs_interruption", 16, 1, lambda c: c in (24, 26, 27),
                   ctypes.c_bool)
        self.check("alternate_mode", 16, 1, lambda c: c in (47, 1047, 1049),
                   ctypes.c_bool)
        self.check("cursor_escape", 16, 1, lambda on: 55 if on else 56)
        self.check("capability_length", 64, 1, lambda n: 0 < n <= 16 and n % 2 == 0,
                   ctypes.c_bool)
        self.check("osc_terminator", 16, 1, lambda c: c in (7, 27),
                   ctypes.c_bool)
        self.check("simple_physical", 16, 1, lambda c: c in (53, 58, 64),
                   ctypes.c_bool)
        self.check("system_physical", 16, 1, lambda c: c in (54, 79, 148, 149, 150),
                   ctypes.c_bool)
        self.check("operator_physical", 16, 1, lambda c: c in (90, 95, 96, 97, 98, 104, 107, 108),
                   ctypes.c_bool)
        self.check("navigation_physical", 16, 1, lambda c: 109 <= c <= 119,
                   ctypes.c_bool)
        self.check("modifier_physical", 16, 1, lambda c: c in (51, 52, 56, 57, 59, 60, 61, 62),
                   ctypes.c_bool)
        self.check("frame_number", 64, 2, lambda n,c: 0 < n <= c,
                   ctypes.c_bool)
        self.check("compose_extent", 32, 2, lambda r,f: r or f)
        self.check("animation_running", 64, 2, lambda s,n: s != 1 and n > 1,
                   ctypes.c_bool)
        self.check("implicit_placement", 64, 2, lambda f,n: f > 0 and not n,
                   ctypes.c_bool)
        self.check("parent_cycle", 32, 4, lambda i,a,n,o: n != 0 and i == a and n == o,
                   ctypes.c_bool)
        self.check("delete_layer", 32, 3, lambda m,a,t: m != 113 or a == t,
                   ctypes.c_bool)
        self.check("external_medium", 32, 3, lambda k,a,m: (k or a == 113) and m != 100,
                   ctypes.c_bool)
        self.check("recheck_pins", 64, 3, lambda b,a,p: b > 0 and a <= b and not p,
                   ctypes.c_bool)
        self.check("bulk_growth", 64, 2, lambda old, rows: 2 * old <= rows,
                   ctypes.c_bool)
        self.check("scroll_count", 16, 2, lambda n, bottom: min(n, bottom + 1))
        self.check("anchors_fit", 16, 3, lambda x, y, cols: max(x, y) < cols,
                   ctypes.c_bool)
        self.check("reusable_rows", 64, 3, lambda old, kept, free: min(max(0, old - kept), free))
        self.check("stack_depth", 64, 1, lambda n: 1 <= n <= 8,
                   ctypes.c_bool)
        self.check("numeric_suffix", 32, 1, lambda c: c in (117, 126),
                   ctypes.c_bool)
        self.check("source_area", 32, 2, lambda w, h: w > 0 and h > 0,
                   ctypes.c_bool)
        self.check("steady_column", 16, 3, lambda x,c,p: not p and x < c,
                   ctypes.c_bool)
        self.check("trim_outside", 64, 4, lambda o,c,l,r: c < o and l >= r,
                   ctypes.c_bool)
        self.check("complete_height", 64, 3, lambda o,r,l: o == r == l + 1,
                   ctypes.c_bool)
        self.check("spare_reset", 64, 3, lambda t,s,e: not t or s > 0 or e > 0,
                   ctypes.c_bool)
        self.check("vertical_zoom", 32, 2, lambda d,s: d > s,
                   ctypes.c_bool)
        self.check("first_deadline", 32, 2, lambda a,b: min(a,b))
        self.check("event_suffix", 16, 2, lambda e,a: bool(e) and a > 1,
                   ctypes.c_bool)
        self.check("empty_modifier", 16, 2, lambda r,m: not r and m == 1,
                   ctypes.c_bool)
        self.check("height_ceiling", 32, 2, lambda c,l: min(65535,max(0,c-l)))
        self.check("tight_row", 64, 2, lambda c,n: c <= n,
                   ctypes.c_bool)
        self.check("reconcile_spares", 64, 3, lambda k,o,s: k < o or bool(s),
                   ctypes.c_bool)
        self.check("retain_history", 64, 2, lambda m,l: m > 0 and l > 0,
                   ctypes.c_bool)
        self.check("loop_setting", 32, 2, lambda p,r: r-1 if r else p)
        self.check("removable_frame", 64, 1, lambda n: n > 1,
                   ctypes.c_bool)
        self.check("shifted_alternate", 32, 3, lambda t,c,s: t != c and bool(s),
                   ctypes.c_bool)
        self.check("modifier_field", 16, 2, lambda r,m: bool(r) or m > 1,
                   ctypes.c_bool)
        self.check("source_rows", 32, 3, lambda o, r, u: max(u, min(o, r)))
        self.check("saved_blank", 32, 2, lambda c, a: min(c, max(0, a - 1)))
        self.check("reflow_offset", 32, 2, lambda x, w: x if x < w else 0)
        self.check("pin_in_blanks", 64, 2, lambda c, n: c >= n,
                   ctypes.c_bool)
        self.check("legacy_spacing", 16, 2, lambda e, z: not e and not z,
                   ctypes.c_bool)
        self.check("cell_append", 64, 2, lambda n, k: n + k <= 128,
                   ctypes.c_bool, boundaries=(124, 125, 127, 128, 129))
        self.check("text_selector", 32, 2, lambda w, s: w > 0 and s == 65038,
                   ctypes.c_bool, boundaries=(65037, 65038, 65039))
        self.check("edit_fits", 64, 3, lambda p, n, f: not p and n <= f,
                   ctypes.c_bool)
        self.check("growth_origin", 32, 3, lambda h, o, r: max(0, h - max(0, r - o)))
        self.check("shrink_count", 32, 2, lambda o, r: max(0, o - r))
        self.check("direct_wrap", 32, 3, lambda p, c, w: not p or c + 1 == w,
                   ctypes.c_bool)
        self.check("compact_spare", 64, 2, lambda s, e: s == e == 0,
                   ctypes.c_bool)
        self.check("reflow_height", 32, 3, lambda o, r, n: r if n else o)
        self.check("retained_line", 64, 2, lambda n, w: n <= w,
                   ctypes.c_bool)
        self.check("unchanged_layers", 64, 3, lambda p, n, a: p == n and not a,
                   ctypes.c_bool)
        self.check("paired_layer", 64, 3, lambda b, a, i: b == a and i < b,
                   ctypes.c_bool)
        self.check("clipped_anchor", 64, 2, lambda i, start: i < start,
                   ctypes.c_bool)
        self.check("trim_floor", 16, 2, lambda rows, cursor: max(rows, cursor + 1), ctypes.c_uint32)
        self.check("resize_row", 64, 3, lambda y, first, rows: max(0, min(y - first, rows - 1)))

    def test_coordinates(self):
        self.check("report_cell", 16, 2, lambda x, n: min(x + 1, n))
        self.check("wide_tail", 16, 2, lambda x, n: x + 1 if x + 1 < n else 0)
        self.check("advance_origin", 64, 2, lambda y, n: y + 1 if y + 1 < n else 0)

    def test_reflow_and_timing(self):
        self.check("reflow_extent", 16, 3, max)
        self.check("frame_delay", 32, 2, lambda gap, elapsed: max(0, gap - elapsed))
        start = self.lib.ratty_layout_erase_start
        start.argtypes = [ctypes.c_uint16, ctypes.c_bool]
        start.restype = ctypes.c_uint16
        end = self.lib.ratty_layout_erase_end
        end.argtypes = [ctypes.c_uint16, ctypes.c_uint16, ctypes.c_bool]
        end.restype = ctypes.c_uint16
        rng = random.Random(7501)
        for i in range(8192):
            points = [0, 1, 65534, 65535, rng.getrandbits(16)]
            index = points[i % 5]
            columns = points[i // 5 % 5] if i < 50 else rng.getrandbits(16)
            split = bool(i // 25 % 2)
            self.assertEqual(start(index, split), max(0, index - split))
            self.assertEqual(end(index, columns, split), min(columns, index + split))

    def test_playback_limits(self):
        top = 2**32 - 1
        self.check("complete_loop", 32, 1, lambda completed: min(top, completed + 1))
        self.check("loops_exhausted", 32, 2, lambda completed, limit: 0 < limit <= completed,
                   ctypes.c_bool)
        self.check("frame_elapsed", 32, 2, lambda previous, delta: min(top, previous + delta))

    def test_placement_and_playback_requests(self):
        self.check("next_placement", 32, 1, lambda current: (current + 1) % 2**32)
        self.check("placement_rank", 32, 2, lambda named, internal: named or 2**32 + internal,
                   ctypes.c_uint64)
        self.check("placement_offset", 32, 2, lambda offset, cell: max(0, min(offset, cell - 1)))
        self.check("select_frame", 32, 3, lambda current, frame, count:
                   frame - 1 if 1 <= frame <= count else current)
        self.check("restart_clock", 32, 2, lambda current, state: current == 1 and state in (2, 3),
                   ctypes.c_bool)

    def test_animation(self):
        frame = self.lib.ratty_layout_next_frame
        frame.argtypes = [ctypes.c_uint32, ctypes.c_uint32, ctypes.c_bool]
        frame.restype = ctypes.c_uint32
        damage = self.lib.ratty_layout_can_append_damage
        damage.argtypes = [ctypes.c_uint64]
        damage.restype = ctypes.c_bool
        rng = random.Random(7501)
        for i in range(8192):
            count = [0, 1, 2, 2**32 - 1, rng.getrandbits(32)][i % 5]
            current = [0, max(0, count - 1), count, rng.getrandbits(32)][i // 5 % 4]
            repeat = bool(i // 20 % 2)
            expected = current + 1 if current + 1 < count else current if current < count and not repeat else 0
            self.assertEqual(frame(current, count, repeat), expected)
            used = i if i < 128 else rng.getrandbits(64)
            self.assertEqual(damage(used), used < 64)

    def test_history(self):
        self.check("history_limit", 64, 2, lambda n, page: max(n, page) if n else 0)
        pull = self.lib.ratty_layout_height_pull
        word = ctypes.c_uint64
        pull.argtypes = [ctypes.POINTER(word), word, ctypes.c_uint8]
        pull.restype = word
        self.assertEqual(pull(None, 1, 1), 0)
        rng = random.Random(7501)
        top = (1 << 64) - 1
        edges = (0, 1, 2, 1 << 63, top - 1, top)
        for i in range(8192):
            history, growth = ((edges[i % 6], edges[i // 6 % 6]) if i < 144
                               else (rng.getrandbits(64), rng.getrandbits(64)))
            bottom = (0, 1, 2, 255)[i // 36 % 4]
            guarded = (word * 3)(top, history, top)
            address = ctypes.cast(ctypes.byref(guarded, ctypes.sizeof(word)), ctypes.POINTER(word))
            moved = min(history, growth) if bottom else 0
            self.assertEqual(pull(address, growth, bottom), moved)
            self.assertEqual(list(guarded), [top, history - moved, top])

    def test_graphics(self):
        self.check("source_span", 32, 2, lambda n, available: min(n or available, available))
        self.check("image_budget", 64, 2, lambda limit, used: max(0, limit - used))
        self.check("clipped_span", 32, 3, lambda x, n, width: max(0, min(n, width - x)))


if __name__ == "__main__":
    unittest.main()
