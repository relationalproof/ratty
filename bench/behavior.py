"""Replay named feature traces against the two persistent native probes."""
import argparse
from dataclasses import dataclass
from hashlib import sha256
import json
from pathlib import Path
import re

from input_check import key, mouse
from probes import ROOT, session
from test_graphics import image, packet

CHUNKS = (1, 7, 16384)
BASELINE = Path(__file__).with_suffix(".json")
SEPARATE = {"Live PTY": "bench/test_tui.py", "Sixel": "bench/test_sixel.py"}


@dataclass(frozen=True)
class Host:
    request: bytes


def cases():
    yield "Legacy keyboard", "control-letter", [Host(key(20, 2, "a", 97))]
    yield "Legacy keyboard", "committed-text", [Host(key(0, text="入力"))]
    yield "VT keyboard modes", "application-cursor", [Host(key(78)), b"\x1b[?1h", Host(key(78))]
    yield "VT keyboard modes", "application-keypad", [b"\x1b[?1035l\x1b=", Host(key(81)), b"\x1b>", Host(key(81))]
    yield "Kitty keyboard", "repeat-release", [
        b"\x1b[>31u", *(Host(key(20, 1, "A", 97, action)) for action in (1, 2, 0))]
    letter = Host(key(20, 0, "a", 97))
    yield "Kitty keyboard", "keyboard-stack", [
        b"\x1b[>1u\x1b[>8u", letter, b"\x1b[<u\x1b[?u", letter]
    press = Host(mouse(0, 1, 12, 47))
    drag = Host(mouse(2, 1, 27, 48, held=True))
    yield "Mouse tracking", "drag", [(20, 6), b"\x1b[?1002h", press, drag, drag, Host(mouse(1, 1, 27, 48))]
    yield "Mouse tracking", "motion-cache", [(20, 6), b"\x1b[?1003h", press, drag, drag, Host(b"m"), drag]
    for mode in (1005, 1006, 1015, 1016):
        distant = Host(mouse(0, 1, 2240, 47))
        yield "Mouse wire format", f"mouse-{mode}", [
            (250, 6), f"\x1b[?1000;{mode}h".encode(), press, distant]
    for suffix in ("h", "l"):
        yield "Alternate scroll", f"scroll-{suffix}", [
            b"\x1b[?1049h", f"\x1b[?1007{suffix}\x1b[?1007$p".encode(), b"\x1b[?1049l"]
    yield "Paste and focus", "paste", [b"\x1b[?2004h", Host(b"Pone\r\ntwo"), Host(b"P\x1b[201~")]
    yield "Paste and focus", "focus", [b"\x1b[?1004h", Host(b"F\1"), Host(b"F\0"), b"\x1bc", Host(b"F\1")]
    yield "Grid, cursor, editing, and SGR", "insert-delete", [
        (8, 3), b"abcde\x1b[2G\x1b[2@xy", b"\x1b[P\x1b[6n"]
    yield "Grid, cursor, editing, and SGR", "styled-erase", [
        b"\x1b[1;38;2;7;8;9;44mcolor", b"\x1b[3G\x1b[K\x1b[0m"]
    for mode in (47, 1047, 1049):
        yield "Screen switching", f"hidden-{mode}", [
            (8, 3), b"x\r\n" * 9, f"\x1b[?{mode}h\x1b[Halt".encode(), (8, 2), (8, 6), (8, 4),
            f"\x1b[?{mode}l\x1b[6n".encode()]
    yield "Resize and history", "wide-reflow", [(8, 3), "abc界xyz".encode() * 6, (5, 4), (12, 3)]
    yield "Resize and history", "history-pull", [(8, 3), b"example\r\n" * 40, (8, 6), (8, 2)]
    yield "Unicode", "emoji-join", ["👩🏾".encode(), "\u200d💻".encode(), b"\x1b[6n"]
    yield "Unicode", "late-selector", [(6, 3), "abcde❤".encode(), "\ufe0f".encode()]
    yield "Device and mode reports", "device", [b"\x1b[c", b"\x1b[>c", b"\x1b[5n\x1b[6n"]
    yield "Device and mode reports", "window", [(11, 5, 8, 16), b"\x1b[14t\x1b[16t\x1b[18t"]
    yield "ANSI and DEC transitions", "insert-mode", [b"word\r\x1b[4hX", b"\x1b[4lY"]
    yield "ANSI and DEC transitions", "origin", [(8, 6), b"\x1b[2;4r\x1b[?6hX", b"\x1b[?6lY"]
    cell = Host(b"L\0\0")
    yield "OSC 8 and OSC 133", "link", [
        b"\x1b]8;id=k;https://example.org\x1b\\go\x1b]8;;\a!", cell, b"\x1b[2J", cell]
    yield "OSC 8 and OSC 133", "prompt", [
        b"\x1b]133;A\a$ ", cell, b"\x1b]133;B\als", Host(b"L\2\0"), b"\r\n\x1b]133;C\aout", Host(b"L\0\1")]
    yield "OSC 52", "clipboard-write", [b"\x1b]52;c;aGk=\a"]
    yield "OSC 52", "clipboard-read", [b"\x1b]52;p;?\x1b", b"\\"]
    text = [(8, 3), "Abc界defg\r\nhello".encode()]
    for rect in (0, 1):
        yield "Text extraction and selection", f"selection-{rect}", [
            *text, Host(bytes([84, 0, 0, 4, 1, rect]))]
    yield "Search", "search-wrap", [*text, Host(b"Sfg")]
    yield "Search", "search-history", [*text, b"\r\nnext" * 5, Host("H界d".encode())]
    yield "Control strings", "split-title", [b"\x1b]2;title\x1b", b"\\"]
    yield "Control strings", "title-to-csi", [b"\x1b]2;title\x1b", b"[2;1HX"]
    yield "Control strings", "request-status", [b"\x1b[31m\x1bP$qm", b"\x1b\\"]
    for name, prefix, suffix in [("scalar", b"ab\xe7", b"\x95\x8c"), ("color", b"\x1b[3", b"1mred")]:
        yield "Session persistence", f"restore-{name}", [prefix, Host(b"V"), suffix, b"\x1b[6n"]
    yield "OSC 5522", "clipboard-transfer", [
        b"\x1b]5522;type=write:id=z\a", b"\x1b]5522;type=wdata:mime=YQ==;YQ==\a", b"\x1b]5522;type=wdata\a"]
    yield "OSC 5522", "clipboard-invalid", [b"\x1b]5522;type=read;!\a"]
    transmit = packet("a=T,i=7,t=d,C=1,s=1,v=1", b"RGBA")
    yield "Kitty graphics", "kitty-placement", [(8, 4, 8, 16), transmit, "image"]
    yield "Kitty graphics", "kitty-before-metrics", [transmit, "image"]
    for name, options in (("columns", "c=2"), ("rows", "r=3"), ("rectangle", "c=2,r=3"),
                          ("offset", "X=12,Y=18"), ("virtual", "U=1,c=2,r=3")):
        data = packet(f"a=T,i=7,s=3,v=2,{options}", b"RGBA" * 6)
        yield "Kitty graphics", f"kitty-deferred-{name}", [
            b"abc", data, "image", (96, 26, 8, 16), "image", b"\x1b[6n"]
    yield "Kitty graphics", "kitty-offset-clamp", [
        (8, 4, 2, 2), packet("a=T,i=7,s=1,v=1,c=2,r=1,X=3,Y=4", b"RGBA"),
        "image", (8, 4, 8, 16), "image", (8, 4, 1, 1), "image"]
    yield from input_transitions()
    yield from screen_transitions()
    yield from host_transitions()
    yield from input_boundaries()
    yield from display_boundaries()
    yield from host_boundaries()
    yield from repeat_cases()
    yield from persistence_cases()
    yield from viewport_cases()
    yield from interaction_cases()
    yield from reflow_checkpoint_cases()
    yield from resize_chain_cases()
    yield from width_then_height_cases()
    yield from scroll_then_drag_cases()
    yield from styled_retype_cases()
    yield from layer_drag_cases()
    yield from keyboard_event_stack_cases()
    yield from drag_resize_cases()
    yield from footer_motion_cases()
    yield from editor_span_cases()
    yield from layer_metric_cases()
    yield from keyboard_stack_edit_cases()
    yield from bulk_height_cases()
    yield from overwrite_glyph_cases()
    yield from layer_replacement_cases()
    yield from key_stack_screen_cases()
    yield from scroll_region_edit_cases()
    yield from standalone_style_cases()
    yield from destructive_backspace_cases()
    yield from step_height_cases()
    yield from editor_key_cases()
    yield from pointer_redraw_cases()
    yield from saved_height_cases()
    yield from visibility_input_cases()
    yield from mouse_resize_cases()
    yield from keyboard_replace_cases()
    yield from saved_color_cases()
    yield from placement_height_cases()
    yield from redraw_cases()
    yield from height_cycle_cases()
    yield from prompt_redraw_cases()
    yield from alternate_key_cases()
    yield from palette_status_cases()
    yield from tab_screen_cases()
    yield from link_overwrite_cases()
    yield from keyboard_resume_cases()
    yield from history_search_cases()
    yield from alternate_height_cases()
    yield from mouse_release_cases()
    yield from editor_checkpoint_cases()
    yield from movement_arity_cases()
    yield from edit_arity_cases()
    yield from shared_anchor_cases()
    yield from line_edit_cases()
    yield from clipped_pointer_cases()
    yield from modifier_release_cases()
    yield from clipboard_focus_cases()
    yield from split_attribute_cases()
    yield from resize_checkpoint_cases()
    yield from short_line_cases()
    yield from pointer_transition_cases()
    yield from attribute_report_cases()
    yield from restored_input_cases()
    yield from scroll_report_cases()
    yield from row_selection_cases()
    yield from anchored_image_cases()
    yield from parser_offset_cases()
    yield from stacked_mode_cases()
    yield from wrap_boundary_cases()
    yield from cropped_image_cases()
    yield from viewport_boundary_cases()
    yield from paste_restore_cases()
    yield from cursor_report_cases()
    yield from nested_checkpoint_cases()
    yield from height_transfer_cases()
    yield from keyboard_negotiation_cases()
    yield from palette_redraw_cases()
    yield from negotiation_restore_cases()
    yield from retained_history_cases()
    yield from placement_edge_cases()
    yield from directional_selection_cases()
    yield from mouse_encoding_cases()
    yield from resize_and_mode_edges()
    yield from input_round_trips()
    yield from split_restores()
    yield from unicode_boundaries()


def input_transitions():
    letter = Host(key(20, 4, "a", 97))
    yield "Legacy keyboard", "consumed-shift", [
        Host(key(20, 1, "A", 97, consumed=1)), Host(key(8, 1, "@", 50, consumed=1))]
    yield "Legacy keyboard", "composition-commit", [
        Host(key(0, text="に", composing=True)), Host(key(0, text="日"))]
    yield "Legacy keyboard", "release-filter", [
        Host(key(78, action=1)), Host(key(78, action=2)), Host(key(78, action=0))]
    yield "VT keyboard modes", "alt-escape", [
        letter, b"\x1b[?1036l", letter, b"\x1b[?1036h", letter]
    back = Host(key(53))
    yield "VT keyboard modes", "backarrow", [back, b"\x1b[?67h", back, b"\x1b[?67l", back]
    tab = Host(key(64, 2, "\t"))
    yield "VT keyboard modes", "modify-other-keys", [tab, b"\x1b[>4;2m", tab, b"\x1b[>4m", tab]
    yield "Kitty keyboard", "flag-union-removal", [
        b"\x1b[>8u", b"\x1b[=3;2u\x1b[?u", letter, b"\x1b[=8;3u\x1b[?u", letter]
    yield "Kitty keyboard", "stack-overflow", [
        b"".join(f"\x1b[>{i}u".encode() for i in range(1, 11)), b"\x1b[?u", b"\x1b[<7u\x1b[?u",
        letter, b"\x1b[<8u\x1b[?u", letter]
    yield "Kitty keyboard", "keyboard-alt-screen", [
        b"\x1b[>8u", b"\x1b[?1049h\x1b[>1u", letter, b"\x1b[?1049l\x1b[?u", letter]
    yield "Kitty keyboard", "associated-text", [
        b"\x1b[>31u", Host(key(20, 1, "Ф", ord("ф"))), Host(key(0, text="e\u0301"))]
    size = (20, 6, 10, 21)
    down = Host(mouse(0, 1, 10, 21))
    up = Host(mouse(1, 1, 10, 21))
    move = Host(mouse(2, 0, 35, 22))
    yield "Mouse tracking", "x10-press-only", [size, b"\x1b[?9h", down, move, up]
    yield "Mouse tracking", "motion-without-button", [
        size, b"\x1b[?1002h", move, b"\x1b[?1003h", move, b"\x1b[?1003l", move]
    yield "Mouse tracking", "tracking-reset", [size, b"\x1b[?1000h", down, b"\x1bc", down]
    yield "Mouse wire format", "pixel-cell-switch", [
        size, b"\x1b[?1000;1006h", down, up, b"\x1b[?1016h", down, up]
    yield "Mouse wire format", "pixel-clipping", [
        size, b"\x1b[?1000;1016h", Host(mouse(0, 1, -1, 1)), Host(mouse(1, 1, 204, 130))]
    yield "Mouse wire format", "wheel-modifiers", [
        size, b"\x1b[?1000;1006h", Host(mouse(0, 4, 10, 21, 2)), Host(mouse(0, 5, 10, 21, 4))]
    yield "Alternate scroll", "scroll-save-restore", [
        b"\x1b[?1007h\x1b[?1007s", b"\x1b[?1007l\x1b[?1007$p", b"\x1b[?1007r\x1b[?1007$p"]
    paste = Host(b"Pline\r\nnext\n")
    yield "Paste and focus", "line-endings", [paste, b"\x1b[?2004h", paste, b"\x1b[?2004l", paste]
    yield "Paste and focus", "control-paste", [
        b"\x1b[?2004h", Host(b"P" + bytes(range(128))), Host("P中文🙂".encode())]
    yield "Paste and focus", "independent-reports", [
        b"\x1b[?1004;2004h", b"\x1b[?1004l", Host(b"F\1"), paste, b"\x1b[?2004l", paste]


def screen_transitions():
    grid = "Grid, cursor, editing, and SGR"
    yield grid, "save-attributes", [
        b"\x1b[34mA\x1b7", b"\x1b[3;3H\x1b[31mB", b"\x1b8C\x1b[6n"]
    yield grid, "erase-wide-tail", [(8, 3), "x界yz".encode(), b"\x1b[3G\x1b[X", b"\x1b[2G!"]
    yield grid, "custom-tabs", [
        (18, 3), b"\x1b[3g\x1b[5G\x1bH", b"\r\tA\tB", b"\x1b[ZC\x1b[6n"]
    yield grid, "tab-counts", [
        (24, 3), b"\x1b[10G", b"\x1b[0I", b"\x1b[0Z", b"\x1b[2;1I", b"\x1b[2Z", b"\x1b[I"]
    yield grid, "mixed-sgr-colors", [
        b"\x1b[1;4:3;38:2:1:2:3;48:5:4;58:2::5:6:7mX", b"\x1b[59;24;38:2:0:8:9:10mY"]
    yield grid, "underline-fallback", [
        b"\x1b[4:5mA", b"\x1b[4:7mB", b"\x1b[4:mC", b"\x1b[4:1:3mD", b"\x1b[4:0mE"]
    yield grid, "short-color-group", [b"\x1b[38:2:1:2;3mA", b"\x1b[0;4:6;58:5:8mB"]
    yield grid, "reverse-index-margin", [
        (8, 5), b"a\r\nb\r\nc\r\nd\r\ne", b"\x1b[2;4r\x1b[2;1H\x1bM", b"\x1b[4;1H\n"]
    yield grid, "underline-color", [
        b"\x1b[4:3;58:2::1:2:3munder", b"\x1b[59mline", b"\x1b[24m!"]
    yield "Screen switching", "cursor-only-save", [
        b"primary\x1b[?1048h", b"\x1b[4;8Hshift", b"\x1b[?1048l!\x1b[6n"]
    yield "Screen switching", "alternate-reentry", [
        b"main\x1b[?47hA", b"\x1b[?47lB", b"\x1b[?47hC", b"\x1b[?47l"]
    history = "Resize and history"
    yield history, "height-across-words", [
        (8, 65), b"\x1b[64;1Ha\r\nb\r\nc", (8, 63), (8, 129), (8, 64), b"\x1b[6n"]
    yield history, "wrapped-saved-cursor", [
        (6, 3), b"abcdn\x1b7efghijk", (4, 4), (10, 3), b"\x1b8X\x1b[6n"]
    yield history, "margin-padding", [
        (5, 3), "abcd界12界".encode(), (6, 3), (4, 4), (9, 3)]
    yield history, "page-eviction", [
        b"".join(f"{i:04d}\r\n".encode() for i in range(530)), (96, 16), (96, 40), b"\x1b[3J"]
    yield history, "trailing-background", [
        (8, 5), b"header\x1b[42m\x1b[J", (8, 2), (8, 5), b"\x1b[0m!"]
    yield history, "wrap-pending-widen", [(5, 3), b"12345", (9, 3), b"6\x1b[6n"]
    for name, parts in [
        ("regional-pair", ("🇺", "🇸", "🇨", "🇦")),
        ("keycap", ("1", "\ufe0f", "\u20e3")),
        ("indic-linker", ("क", "्", "ष")),
        ("hangul-jamo", ("ᄀ", "ᅡ", "ᆨ")),
        ("skin-tone", ("👍", "🏽")),
        ("prepend-mark", ("\u0600", "A", "\u0301")),
    ]:
        yield "Unicode", name, [b"\x1b[?2027h", *(part.encode() for part in parts), b"\x1b[6n"]
    yield "Unicode", "grapheme-mode-resume", [
        b"\x1b[?2027h\x1b[?2027s", b"\x1b[?2027la", b"\x1b[?2027r", "\u0301".encode()]
    yield "Device and mode reports", "resize-reports", [
        (12, 5, 8, 16), b"\x1b[?2048h", (12, 5, 10, 20), (13, 6), b"\x1b[?2048l", (8, 3)]
    yield "Device and mode reports", "status-margins", [
        (12, 6), b"\x1b[2;5r", b"\x1bP$qr\x1b\\", b"\x1bP$q?\x1b\\"]
    yield "Device and mode reports", "unknown-mode", [
        b"\x1b[?9999h\x1b[?9999$p", b"\x1b[9999$p"]
    modes = "ANSI and DEC transitions"
    yield modes, "sync-resize", [b"\x1b[?2026hA", (20, 6), b"\x1b[?2026$p", b"\x1b[?2026l"]
    yield modes, "autowrap-save", [
        (4, 2), b"\x1b[?7s\x1b[?7labcde", b"\x1b[?7rfg", b"\x1b[6n"]
    yield modes, "horizontal-origin", [
        (10, 5), b"\x1b[?69h\x1b[3;8s\x1b[?6h", b"ABCDEFG\x1b[6n", b"\x1b[?6;69l"]
    yield modes, "cursor-visibility-reset", [b"\x1b[?25l", b"\x1b[?25$p", b"\x1bc", b"\x1b[?25$p"]


def host_transitions():
    links = "OSC 8 and OSC 133"
    yield links, "overwrite-link", [
        b"\x1b]8;id=a;https://example.org/a;b\x1b\\xy\x1b]8;;\a", Host(b"L\1\0"),
        b"\r!", Host(b"L\0\0"), Host(b"L\1\0")]
    yield links, "prompt-exit", [
        b"\x1b]133;A\a$ \x1b]133;B\aid", b"\r\n\x1b]133;C\aresult", Host(b"L\1\1"),
        b"\x1b]133;D;0\a\r\n\x1b]133;A\a> ", Host(b"L\0\2")]
    yield "OSC 52", "clipboard-clear", [b"\x1b]52;c;\x1b\\", b"\x1b]52;c;?\a"]
    yield "OSC 52", "clipboard-selectors", [b"\x1b]52;cp;5Lit5paH\a", b"\x1b]52;;?\x1b\\"]
    selection = "Text extraction and selection"
    yield selection, "tracked-reflow", [
        (8, 3), "ab界efghijkl\r\nmore".encode(), Host(b"a\2\0\3\1"), b"\r\nnext",
        Host(b"a"), (6, 3), Host(b"a"), (12, 3), Host(b"a")]
    yield selection, "word-wide-boundary", [
        (6, 3), "abcde界e\u0301/xy".encode(), Host(b"w\1\1"), Host(b"w\3\1")]
    yield selection, "select-all-trim", [
        (8, 3), b"   abc\r\n  xyz  \r\n", Host(b"A"), Host(b"A\3\0"), b"\x1b[2J", Host(b"A")]
    yield selection, "reverse-drag", [
        (8, 3), b"one\r\ntwo\r\nthree", Host(b"T\3\2\1\0\0"), Host(b"T\3\2\1\0\1")]
    yield "Search", "overlapping-matches", [b"aaaa", Host(b"Saa"), Host(b"Saaa")]
    yield "Search", "case-fold", [b"Abc ABC abc", Host(b"Sabc"), Host(b"HABC")]
    yield "Search", "search-alternate", [
        b"main", b"\x1b[?1049halt", Host(b"Smain"), Host(b"Salt"), b"\x1b[?1049l", Host(b"Smain")]
    yield "Search", "hard-break", [(6, 3), b"hello\r\nworld", Host(b"So\nw"), Host(b"Sow")]
    yield "Control strings", "cancel-title", [b"\x1b]2;discard", b"\x18OK", b"\x1b]2;kept\a"]
    yield "Control strings", "ignored-strings", [
        b"A\x1b_hidden", b"\x1b\\B\x1b^private\x1b\\C", b"\x1bXmessage\x1b\\D"]
    yield "OSC 5522", "clipboard-alias", [
        b"\x1b]5522;type=write:id=7\a", b"\x1b]5522;type=wdata:mime=YQ==;Y\a",
        b"\x1b]5522;type=wdata:mime=YQ==;Q==\a", b"\x1b]5522;type=walias:mime=YQ==;Yg==\a",
        b"\x1b]5522;type=wdata\a"]
    yield "OSC 5522", "clipboard-primary", [b"\x1b]5522;type=read:loc=primary;LiB0ZXh0L3BsYWlu\x1b\\"]
    restore = Host(b"V")
    persistence = "Session persistence"
    yield persistence, "restore-pending-wrap", [(4, 3), b"abcd", restore, b"e\x1b[6n"]
    yield persistence, "restore-tab-wrap", [
        (18, 3), b"\x1b[17GAB\t", b"\x1b[I", b"\x1b[Z", restore, b"C\x1b[6n"]
    yield persistence, "restore-osc-escape", [b"\x1b]2;hello\x1b", restore, b"\\X"]
    yield persistence, "restore-dcs", [b"\x1b[32m\x1bP$q", restore, b"m\x1b\\"]
    yield persistence, "restore-keyboard", [
        b"\x1b[>8u\x1b[>3u", restore, b"\x1b[<u\x1b[?u", Host(key(20, 0, "a", 97))]
    yield persistence, "restore-grapheme", [
        b"\x1b[?2027h", "👩\u200d".encode(), restore, "💻".encode(), b"\x1b[6n"]
    yield persistence, "restore-margins", [
        (8, 6), b"\x1b[2;5r\x1b[?6h", restore, b"\x1b[4;1Hrow\r\nnext\x1b[6n"]
    transmit = packet("a=T,i=7,t=d,C=1,s=1,v=1", b"RGBA")
    yield "Kitty graphics", "kitty-place-twice", [
        (8, 4, 8, 16), transmit, b"\x1b[2;2H", packet("a=p,i=7,p=9,C=1,c=2,r=1", b""), "image"]
    yield "Kitty graphics", "kitty-replace-image", [
        (8, 4, 8, 16), transmit, "image", packet("a=T,i=7,C=1,s=2,v=1", b"ABCDEFGH"), "image"]


def input_boundaries():
    legacy = "Legacy keyboard"
    yield legacy, "control-space-null", [Host(key(63, 2, " ", 32)), Host(key(8, 3, "@", 50))]
    yield legacy, "layout-alt-control", [Host(key(20, 6, "ф", ord("ф"))), Host(key(20, 6, "a", 97))]
    yield legacy, "shift-tab-repeat", [Host(key(64, 1, "\t", action=a)) for a in (1, 2, 0)]
    yield legacy, "composing-function", [Host(key(78, composing=True)), Host(key(78))]
    modes = "VT keyboard modes"
    cursor = Host(key(78))
    yield modes, "cursor-save-reset", [
        b"\x1b[?1h\x1b[?1s", b"\x1b[?1l", cursor, b"\x1b[?1r", cursor, b"\x1bc", cursor]
    keypad = Host(key(81))
    yield modes, "keypad-numlock", [b"\x1b[?66h", keypad, b"\x1b[?1035l", keypad, b"\x1b[?66l", keypad]
    shifted = Host(key(49, 1, ":", ord(";")))
    yield modes, "modify-consumed", [b"\x1b[>4;2m", shifted, Host(key(49, 1, ":", ord(";"), consumed=1))]
    yield modes, "modified-backarrow", [
        b"\x1b[?67h", Host(key(53, 2)), Host(key(53, 4)), b"\x1b[?67l", Host(key(53, 2))]
    kitty = "Kitty keyboard"
    yield kitty, "disambiguate-escape", [Host(key(120)), b"\x1b[>1u", Host(key(120)), Host(key(120, action=0))]
    yield kitty, "alternate-layout-shift", [b"\x1b[>13u", shifted, Host(key(20, 1, "Ф", ord("ф")))]
    yield kitty, "report-locks", [b"\x1b[>31u", *(Host(key(20, mod, "A", 97)) for mod in (16, 32, 49))]
    yield kitty, "pop-empty-stack", [b"\x1b[<3u\x1b[?u", cursor, b"\x1b[>8u\x1b[<2u\x1b[?u", cursor]
    yield kitty, "stack-reset", [b"\x1b[>31u\x1b[>1u", b"\x1bc", b"\x1b[<u\x1b[?u", shifted]
    yield kitty, "unmapped-commit", [b"\x1b[>24u", Host(key(0, text="👩🏾‍💻")), Host(key(0, text="入力"))]
    size = (32, 8, 10, 21)
    press = Host(mouse(0, 1, 10, 21))
    release = Host(mouse(1, 1, 10, 21))
    motion = Host(mouse(2, 1, 11, 22, held=True))
    tracking = "Mouse tracking"
    yield tracking, "tracking-disabled-mid-drag", [
        size, b"\x1b[?1002h", press, b"\x1b[?1002l", motion, release]
    yield tracking, "tracking-x10-takeover", [
        size, b"\x1b[?1003h", press, b"\x1b[?9h", motion, release, press]
    yield tracking, "same-cell-pixels", [
        size, b"\x1b[?1003;1016h", press, motion, motion, Host(mouse(2, 1, 12, 23, held=True))]
    yield tracking, "motion-after-resize", [
        size, b"\x1b[?1003;1006h", motion, (32, 8, 5, 10), motion]
    wire = "Mouse wire format"
    yield wire, "legacy-coordinate-limit", [
        (250, 6), b"\x1b[?1000h", Host(mouse(0, 1, 2220, 3)), Host(mouse(0, 1, 2230, 3))]
    yield wire, "extended-buttons", [
        size, b"\x1b[?1000;1006h", *(Host(mouse(0, btn, 10, 21)) for btn in (6, 7, 8, 11))]
    yield wire, "urxvt-release", [size, b"\x1b[?1000;1015h", press, release, b"\x1b[?1015l", release]
    yield wire, "utf8-modified-wheel", [
        (250, 6), b"\x1b[?1000;1005h", Host(mouse(0, 4, 2000, 40, 7)), Host(mouse(0, 5, 2240, 40, 1))]
    yield "Alternate scroll", "scroll-mode-reset", [
        b"\x1b[?1007l", b"\x1b[?1049h\x1b[?1007$p", b"\x1bc", b"\x1b[?1007$p"]
    paste = Host(b"P\r\n\r\n")
    reports = "Paste and focus"
    yield reports, "paste-screen-switch", [
        b"\x1b[?2004h", b"\x1b[?1049h", paste, b"\x1b[?1049l", paste]
    yield reports, "focus-save-restore", [
        b"\x1b[?1004h\x1b[?1004s", b"\x1b[?1004l", Host(b"F\0"), b"\x1b[?1004r", Host(b"F\0")]
    yield reports, "paste-reset", [b"\x1b[?2004h", paste, b"\x1bc", paste]
    yield reports, "paste-delimiters", [
        b"\x1b[?2004h", Host(b"P\x1b[200~A\x1b[201~B"), Host(b"P\x00\x7f\rX")]


def display_boundaries():
    grid = "Grid, cursor, editing, and SGR"
    yield grid, "line-insertion-region", [
        (6, 5), b"a\r\nb\r\nc\r\nd\r\ne", b"\x1b[2;4r\x1b[3H\x1b[L", b"\x1b[M"]
    yield grid, "repeat-across-margin", [(6, 3), b"ab\x1b[7b", b"\x1b[6n"]
    yield grid, "blank-tail-color", [(6, 3), b"abcde\x1b[42m", b"\x1b[2G\x1b[2P", b"\x1b[1K"]
    yield grid, "sgr-independent-resets", [
        b"\x1b[1;2;3;4;7;8;9mA", b"\x1b[22;24;28mB", b"\x1b[23;27;29mC"]
    yield grid, "palette-to-rgb", [
        b"\x1b[38;5;255;48;5;0mX", b"\x1b[38;2;0;128;255;49mY", b"\x1b[39mZ"]
    yield grid, "tab-stop-clear-current", [(20, 3), b"\t\x1b[g", b"\r\tA", b"\x1b[Z\x1b[6n"]
    yield grid, "wide-insert-boundary", [(7, 2), "a界b界".encode(), b"\x1b[2G\x1b[2@", b"\x1b[2P"]
    yield grid, "absolute-relative-cursor", [
        (10, 5), b"\x1b[3d\x1b[5G@", b"\x1b[2e\x1b[3a!", b"\x1b[2F\x1b[6n"]
    yield "Screen switching", "nested-alternate-save", [
        b"\x1b[2;3Hmain", b"\x1b[?1049hA", b"\x1b[?1049hB", b"\x1b[?1049l\x1b[6n"]
    yield "Screen switching", "reset-on-alternate", [
        b"primary", b"\x1b[?1049hsecondary", b"\x1bc", b"\x1b[?1049l\x1b[6n"]
    yield "Screen switching", "hidden-style", [
        b"\x1b[31mred", b"\x1b[?1049h\x1b[32mgreen", b"\x1b[?1049l!"]
    history = "Resize and history"
    yield history, "ascii-single-row", [(5, 1), b"a\r\nbb\r\nccc\r\n", (5, 4), b"\x1b[6n"]
    yield history, "soft-wrap-history-clear", [(5, 3), b"abcde" * 8, b"\x1b[3J", (10, 4)]
    yield history, "empty-height-rebound", [(12, 6), b"\x1b[5;4H", (12, 2), (12, 7), b"\x1b[6n"]
    yield history, "retained-predecessor", [(4, 3), b"abcdefghijklmn", (3, 2), (7, 3), (4, 4)]
    yield history, "styled-wrap-reflow", [(5, 3), b"\x1b[31m12345\x1b[34m67890", (8, 3), (4, 4)]
    yield history, "scroll-region-history", [
        (6, 5), b"1\r\n2\r\n3\r\n4\r\n5", b"\x1b[2;4r\x1b[4;1H\n\n", b"\x1b[r", (6, 7)]
    yield history, "damage-word-seam", [
        (4, 66), b"\x1b[63;66r\x1b[66;1Hx\r\ny\r\nz", b"\x1b[63;1H\x1bM", (4, 64)]
    yield history, "bulk-ascii-reflow", [(12, 5), b"row 12345\r\n" * 24, (7, 4), (12, 6)]
    for name, parts in [
        ("emoji-text-presentation", ("⌚", "\ufe0e")),
        ("zwj-family", ("👨", "\u200d👩", "\u200d👧", "\u200d👦")),
        ("rainbow-flag", ("🏳", "\ufe0f", "\u200d", "🌈")),
        ("combining-stack", ("e", "\u0301", "\u0327")),
        ("regional-odd", ("🇦", "🇧", "🇨")),
        ("tag-flag", ("🏴", "\U000e0067\U000e0062", "\U000e007f")),
    ]:
        yield "Unicode", name, [b"\x1b[?2027h", *(p.encode() for p in parts), b"\x1b[6n"]
    yield "Unicode", "combining-after-wrap", [(4, 2), b"abcd", "\u0301".encode(), b"e"]
    yield "Unicode", "ideograph-padding", [(5, 2), b"abcd", "界".encode(), b"\x1b[6n"]
    reports = "Device and mode reports"
    yield reports, "color-scheme", [Host(b"f\1"), b"\x1b[?2031h", Host(b"f\0"), Host(b"f\1"), b"\x1b[?2031l"]
    yield reports, "origin-cursor-query", [(8, 5), b"\x1b[2;4r\x1b[?6h\x1b[2;3H", b"\x1b[6n\x1b[?6n"]
    yield reports, "status-cursor-shape", [b"\x1b[5 q", b"\x1bP$q q\x1b\\", b"\x1b[0 q"]
    yield reports, "window-after-resize", [(17, 4, 9, 18), b"\x1b[14t", (9, 6, 6, 15), b"\x1b[16t\x1b[18t"]
    modes = "ANSI and DEC transitions"
    yield modes, "newline-mode", [(6, 4), b"abc\x1b[20h\nx", b"\x1b[20l\ny", b"\x1b[6n"]
    yield modes, "column-mode-gate", [b"\x1b[?3h\x1b[?3$p", b"\x1b[?40h\x1b[?3h\x1b[?3$p", b"\x1b[?3l"]
    yield modes, "cursor-blink-save", [b"\x1b[?12h\x1b[?12s", b"\x1b[?12l\x1b[?12$p", b"\x1b[?12r\x1b[?12$p"]
    yield modes, "reverse-wrap", [(4, 2), b"\x1b[?45habcde", b"\b\bX", b"\x1b[?45l\x1b[6n"]


def host_boundaries():
    grid = "Grid, cursor, editing, and SGR"
    yield grid, "repeat-wide-tail", [(6, 2), "界".encode(), b"\x1b[2b", b"\x1b[b"]
    yield grid, "repeat-base", ["e\u0301".encode(), b"\x1b[2b"]
    yield grid, "repeat-default-zero", [b"\x1b[3b", b"x\x1b[b", b"\x1b[0b"]
    yield grid, "repeat-after-style", [b"x\x1b[31m", b"\x1b[2b", b"\x1b[m!"]
    yield grid, "repeat-after-motion", [b"abc", b"\x1b[2;1H", b"\x1b[2b"]
    link = b"\x1b]8;id=xy;https://example.org/\a"
    end = b"\x1b]8;;\a"
    yield "OSC 8 and OSC 133", "link-wrap", [
        (5, 3), link + b"abcdef" + end, Host(b"L\4\0"), Host(b"L\0\1"), Host(b"L\1\1")]
    yield "OSC 8 and OSC 133", "prompt-link", [
        b"\x1b]133;A\a" + link + b"$" + end, Host(b"L\0\0"), b"\x1b]133;B\aX", Host(b"L\1\0")]
    yield "OSC 8 and OSC 133", "link-switch", [
        link + b"M" + end, b"\x1b[?1049h\x1b[HA", Host(b"L\0\0"), b"\x1b[?1049l", Host(b"L\0\0")]
    yield "OSC 52", "clipboard-split-utf8", [b"\x1b]52;s;5Li", b"t5paH\x1b", b"\\"]
    yield "OSC 52", "clipboard-invalid-base64", [b"\x1b]52;c;!\a", b"\x1b]52;s;?\a"]
    yield "OSC 52", "clipboard-cancel", [b"\x1b]52;p;YQ==", b"\x18X", b"\x1b]52;c;?\a"]
    yield "OSC 5522", "clipboard-incomplete", [
        b"\x1b]5522;type=write\a", b"\x1b]5522;type=wdata:mime=YQ==;Y\a", b"\x1b]5522;type=wdata\a"]
    yield "OSC 5522", "clipboard-replace", [
        b"\x1b]5522;type=write\a", b"\x1b]5522;type=wdata:mime=YQ==;YQ==\a",
        b"\x1b]5522;type=write:id=y\a", b"\x1b]5522;type=wdata\a"]
    selection = "Text extraction and selection"
    yield selection, "combining-selection", [
        (6, 3), "ae\u0301界bc".encode(), Host(b"T\1\0\3\0\0"), Host(b"T\3\0\4\0\1")]
    yield selection, "wrapped-word", [(6, 3), b" a-long-word!", Host(b"w\2\1"), Host(b"w\0\2")]
    yield selection, "history-select-all", [
        (6, 3), b"line\r\n" * 9, Host(b"A"), b"\x1b[3J", Host(b"A")]
    yield "Search", "search-after-history-clear", [
        (7, 3), b"needle\r\n" + b"more\r\n" * 4, Host(b"Hneedle"), b"\x1b[3J", Host(b"Hneedle")]
    yield "Search", "search-combining", [
        "e\u0301 café".encode(), Host("Se\u0301".encode()), Host("Sé".encode())]
    yield "Search", "search-reflow", [
        (8, 3), b"12345needle", Host(b"Sneedle"), (6, 4), Host(b"Sneedle"), (12, 3), Host(b"Sneedle")]
    yield "Control strings", "osc-to-osc", [b"\x1b]2;first\x1b", b"]2;second\a"]
    yield "Control strings", "split-status-style", [
        b"\x1b[1;4;31m", b"\x1bP$q", b"m\x1b", b"\\"]
    yield "Control strings", "substitute-capabilities", [
        b"\x1bP+q5463;524742", b"\x1aX", b"\x1b[6n"]
    yield "Control strings", "cancel-dcs", [b"\x1bP$q", b"\x18ok", b"\x1b[6n"]
    restore = Host(b"V")
    persist = "Session persistence"
    yield persist, "restore-history-erase", [(5, 3), b"abcde" * 8, b"\x1b[3J", restore, b"z"]
    yield persist, "restore-sgr-subparams", [b"\x1b[38:2::1:", restore, b"2:3mX"]
    yield persist, "restore-alternate-cursor", [
        b"main\x1b[?1049h\x1b[Halt", restore, b"\x1b[?1049l!", b"\x1b[6n"]
    yield persist, "restore-clipboard", [b"\x1b]52;c;Y", restore, b"Q==\a"]
    yield persist, "restore-focus-paste", [
        b"\x1b[?1004;2004h", restore, Host(b"F\1"), Host(b"Pclip\n")]
    yield persist, "restore-repeat", [b"abc\x1b[2", restore, b"b"]
    size = (8, 4, 8, 16)
    graphics = "Kitty graphics"
    rgb = packet("a=t,i=7,s=2,v=2,f=24", bytes(range(12)))
    place = packet("a=p,i=7,p=4,C=1")
    yield graphics, "kitty-transmit-place-delete", [
        size, rgb, "image", place, "image", packet("a=d,d=i,i=7"), "image"]
    yield graphics, "kitty-multipart", [
        size, packet("a=T,i=7,f=24,s=2,v=1,m=1", b"ABC"), packet("m=0", b"DEF"), "image"]
    yield graphics, "kitty-cropped", [
        size, rgb, packet("a=p,i=7,p=3,x=1,y=1,w=1,h=1,c=2,r=1"), "image"]
    yield graphics, "kitty-negative-layer", [
        size, rgb, packet("a=p,i=7,p=1,z=-2,C=1"), "image", packet("a=d,d=z,z=-2"), "image"]
    yield graphics, "kitty-scroll-placement", [
        size, b"\x1b[3;2H", rgb, place, "image", b"\x1b[4;1H\n", "image"]


def repeat_cases():
    grid = "Grid, cursor, editing, and SGR"
    # Force REP to depend on the printable scalar, even across erasure,
    # scrolling, an attribute change, or a different active screen.
    for name, setup, change in [
        ("carriage-return", b"AB", b"\r"),
        ("erase-line", b"xy", b"\x1b[2K"),
        ("erase-screen", b"header", b"\x1b[2J\x1b[H"),
        ("position-restore", b"x\x1b7yz", b"\x1b8"),
        ("tab", b"text", b"\t"),
        ("after-line-feed", b"one", b"\n"),
        ("after-backspace", b"ab", b"\b"),
        ("hard-reset", b"abc", b"\x1bc"),
        ("scroll", b"x\r\ny\r\nz", b"\r\n"),
        ("wide-motion", "甲乙丙".encode(), b"\r\n"),
        ("emoji-join", "👩🏾\u200d💻".encode(), b"\r\n"),
        ("mark-motion", "e\u0301".encode(), b"\x1b[2;2H"),
        ("insert-mode", b"abcdef", b"\x1b[2G\x1b[4h"),
        ("disable-wrap", b"start", b"\x1b[?7l\x1b[9G"),
        ("color-motion", b"\x1b[31mred", b"\x1b[34m\r\n"),
        ("alternate-entry", b"A", b"\x1b[?1049h"),
        ("alternate-return", b"A\x1b[?1049hB", b"\x1b[?1049l"),
        ("retained-screen", b"abc\x1b[?47hX", b"\x1b[?47l"),
    ]:
        yield grid, "repeat-" + name, [(9, 3), setup, change, b"\x1b[3b", b"\x1b[6n"]
    yield grid, "repeat-parameter-count", [b"X", b"\x1b[2;4b", b"\x1b[1b"]
    yield grid, "repeat-explicit-space", [b"ab c ", b"\r", b"\x1b[3b"]
    yield grid, "repeat-through-query", [b"Z", b"\x1b[6n\x1b[5n", b"\x1b[b"]
    yield grid, "repeat-clipped-wide", [(5, 2), "界".encode(), b"\x1b[3b"]
    yield "Resize and history", "repeat-after-shrink", [(8, 3), b"ab\r\ncd\r\n", (4, 2), b"\x1b[2b"]
    yield "Resize and history", "repeat-after-widen", [(3, 2), b"abcdef", (9, 3), b"\x1b[b"]


def persistence_cases():
    persist = "Session persistence"
    restore = Host(b"V")
    for name, first, second in [
        ("repeat-moved", b"abc\x1b[2;1H", b"\x1b[2b"),
        ("repeat-erased", b"lost\x1b[2J\x1b[H\x1b[", b"2b"),
        ("repeat-wide", "甲乙\r\n".encode(), b"\x1b[2b"),
        ("repeat-switched", b"a\x1b[?1049hb\x1b[?1049l", b"\x1b[b"),
        ("repeat-reset", b"Z\x1bc", b"\x1b[2b"),
        ("repeat-partial-scalar", b"A\r\n\xe7", b"\x95\x8c\x1b[b"),
        ("saved-pen", b"\x1b[4:3;32mA\x1b7\x1b[0mB", b"\x1b8C"),
        ("tab-stops", b"\x1b[3g\x1b[4G\x1bH\r", b"\tA"),
        ("charset-reset", b"\x1b[31mX\x1b", b"cY"),
        ("mode-save", b"\x1b[?25s\x1b[?25l", b"\x1b[?25r\x1b[?25$p"),
        ("multi-capability", b"\x1bP+q5463;52", b"4742\x1b\\"),
        ("can-status", b"\x1b[1m\x1bP$qm", b"\x18Z"),
        ("split-osc-link", b"\x1b]8;id=m;https://exa", b"mple.org\aL\x1b]8;;\a"),
        ("partial-osc-status", b"\x1b]7501;state=", b"done\a"),
        ("split-color", b"\x1b[48;2;3;", b"4;5mZ"),
        ("insert", b"abcd\r\x1b[4h", b"X\x1b[4lY"),
        ("no-autowrap", b"\x1b[?7labcdefgh", b"XY"),
        ("wide-tail", "123456界".encode(), b"Z"),
    ]:
        yield persist, "checkpoint-" + name, [(8, 3), first, restore, second, b"\x1b[6n"]
    yield persist, "restore-scroll-transfer", [
        (6, 3), b"row\r\n" * 15, (6, 6), restore, (6, 2), restore, (6, 5)]
    yield persist, "restore-active-keypad", [b"\x1b[?1035l\x1b=", restore, Host(key(81)), b"\x1b>"]
    yield persist, "restore-keyboard-pop", [
        b"\x1b[>31u\x1b[>1u", restore, b"\x1b[<u", Host(key(20, 1, "A", 97)), b"\x1b[?u"]
    yield persist, "restore-right-edge-policy", [(5, 2), b"12345", restore, b"X"]
    yield persist, "restore-saved-wrap-policy", [
        (18, 3), b"\x1b[17GAB\x1b[Z\x1b7\r", restore, b"\x1b8X"]
    yield persist, "restore-retained-wrap-policy", [
        (18, 3), b"\x1b[17GAB\x1b[Z\x1b[?1049h\x1b[Halt", restore, b"\x1b[?1049lX"]


def viewport_cases():
    history = "Resize and history"
    for name, setup, sizes in [
        ("bottom-anchor", b"example\r\n" * 80, [16, 40, 26]),
        ("empty-history", b"top", [1, 9, 3]),
        ("saved-bottom", b"row\r\n" * 65 + b"\x1b7", [4, 32, 8]),
        ("non-bottom", b"abc\r\n" * 30 + b"\x1b[2;3H", [6, 12, 3]),
        ("mixed-width", "a界b\r\n".encode() * 30, [8, 20, 3]),
        ("trailing-tabs", b"body\r\n" * 10 + b"\t", [4, 8, 2]),
        ("erased-bottom", b"data\r\n" * 20 + b"\x1b[2J", [3, 9, 6]),
        ("styled-lines", b"\x1b[35mrow\r\n" * 33, [6, 11, 5]),
    ]:
        yield history, "height-" + name, [(12, 8), setup, *((12, h) for h in sizes), b"\x1b[6n"]
    yield history, "grow-past-history", [(5, 2), b"old\r\nmore\r\nlast", (5, 8), (5, 1), (5, 4)]
    yield history, "reflow-after-clear", [(8, 4), b"1234567890" * 9, b"\x1b[3J", (5, 4), (10, 3)]
    yield history, "wrap-pending-height", [(5, 3), b"a\r\nb\r\n12345", (5, 2), (5, 4), b"6"]
    yield history, "retained-combining", [(6, 3), "abce\u0301defgh".encode() * 4, (4, 4), (9, 4)]
    yield history, "row-mask-three-words", [(3, 130), b"\x1b[129;1HA\r\nB\r\nC", (3, 64), (3, 129)]
    yield history, "history-before-tab", [(18, 4), b"old\r\n" * 10 + b"abc\tX", (9, 5), (18, 4)]
    yield history, "log-with-rgb", [(10, 3), b"\x1b[38;2;1;2;3mlog\x1b[0m\r\n" * 30, (6, 5), (14, 3)]
    yield history, "reflow-empty-tail", [(6, 4), b"abcde\r\n\r\nX", (3, 5), (12, 2)]
    modes = "ANSI and DEC transitions"
    yield modes, "cursor-visibility-brackets", [b"\x1b[?25l", b"X", b"\x1b[?25h", b"\x1b[?25$p"]
    yield modes, "cursor-visibility-list", [b"\x1b[?25;7l", b"\x1b[?7$p\x1b[?25$p", b"\x1b[?7;25h"]
    yield modes, "cursor-visibility-split", [b"\x1b[?2", b"5lX\x1b[?", b"25h"]
    yield modes, "visibility-wrap", [(4, 2), b"word\x1b[?25l", b"\x1b[?25hX"]
    yield modes, "sync-with-size-report", [
        b"\x1b[?2048;2026h", (12, 6, 7, 14), b"\x1b[?2026$p", b"\x1b[?2048l"]
    yield modes, "insert-mode-reset", [b"\x1b[4h", b"\x1bc", b"ab\rX", b"\x1b[4$p"]
    yield modes, "origin-mode-reset", [(9, 5), b"\x1b[2;4r\x1b[?6h", b"\x1bc", b"\x1b[6n"]
    yield modes, "save-cursor-flags", [b"\x1b[?7;25s", b"\x1b[?7;25l", b"\x1b[?25;7r\x1b[?7$p"]


def interaction_cases():
    selection = "Text extraction and selection"
    for name, start, end, inside, rect, reverse in [
        ("forward-box", (1, 0), (6, 2), (4, 1), 1, 0),
        ("reverse-box", (6, 2), (1, 0), (0, 1), 1, 1),
        ("reverse-lines", (5, 1), (2, 0), (7, 0), 0, 1),
        ("one-cell", (2, 0), (2, 0), (2, 0), 0, 0),
    ]:
        yield selection, "drag-" + name, [
            (8, 3), b"ABCDEFGH\r\nxy\r\nabcdefgh",
            Host(bytes([79, *start, *end, rect, *inside, reverse])),
            Host(bytes([84, *start, *end, rect]))]
    yield selection, "word-between-lines", [
        (10, 3), b"foo bar\r\nbaz qux", Host(b"w\1\0\5\1"), Host(b"w\5\1\1\0")]
    yield selection, "line-with-padding", [
        (5, 3), "abcd界xy".encode(), Host(b"A\3\0"), Host(b"A\1\1")]
    yield selection, "selection-after-grow", [
        (8, 3), b"alpha\r\nbeta", Host(b"a\1\0\2\1"), (8, 6), Host(b"a")]
    yield selection, "selection-after-scroll", [
        (8, 3), b"first\r\nsecond", Host(b"a\1\0\2\1"), b"\r\nlast\r\nend", Host(b"a")]
    yield "Search", "case-repeat", [b"A\x1b[4b", Host(b"Saaa"), Host(b"HAA")]
    yield "Search", "styled-search", [b"ab\x1b[31mcd\x1b[0mef", Host(b"Sbcde"), Host(b"Hbcde")]
    yield "Search", "emoji-search", ["👩🏾\u200d💻 dev".encode(), Host("S👩🏾\u200d💻".encode())]
    yield "Search", "search-after-erase", [b"alpha beta", Host(b"Sbeta"), b"\x1b[7G\x1b[K", Host(b"Sbeta")]
    yield "Search", "search-after-repeat-motion", [b"AB\r\n\x1b[3b", Host(b"SBBB"), Host(b"HBB")]
    yield "Search", "search-after-height-pull", [
        (8, 3), b"needle\r\none\r\ntwo\r\nthree", Host(b"Hneedle"), (8, 6), Host(b"Sneedle")]
    yield "Kitty keyboard", "release-after-pop", [
        b"\x1b[>31u", Host(key(20, 0, "a", 97)), b"\x1b[<u", Host(key(20, action=0))]
    yield "Kitty keyboard", "alternate-stack-reset", [
        b"\x1b[>8u\x1b[?1049h\x1b[>31u", b"\x1bc", b"\x1b[?u", Host(key(78))]
    yield "Kitty keyboard", "repeated-arrow", [
        b"\x1b[>3u", *(Host(key(78, 3, action=action)) for action in (1, 2, 0))]
    yield "VT keyboard modes", "legacy-after-kitty", [
        b"\x1b[?1h\x1b[>8u", Host(key(78)), b"\x1b[<u", Host(key(78))]
    yield "VT keyboard modes", "backspace-control-toggle", [
        Host(key(53, 2)), b"\x1b[?67h", Host(key(53, 2)), b"\x1bc", Host(key(53, 2))]
    yield "Paste and focus", "reports-after-resize", [
        b"\x1b[?1004;2004h", (14, 5), Host(b"F\0"), Host(b"PX\nY"), Host(b"F\1")]
    yield "Paste and focus", "paste-after-mode-save", [
        b"\x1b[?2004h\x1b[?2004s", b"\x1b[?2004l", Host(b"PX"), b"\x1b[?2004r", Host(b"PX")]
    yield "Mouse tracking", "drag-after-grow", [
        (12, 3), b"\x1b[?1002;1006h", Host(mouse(0, 1, 1, 1)),
        (12, 6), Host(mouse(2, 1, 10, 84, held=True)), Host(mouse(1, 1, 10, 84))]
    yield "Mouse wire format", "pixel-after-metrics", [
        (12, 3, 7, 14), b"\x1b[?1000;1016h", Host(mouse(0, 3, 42, 28)),
        (12, 3, 10, 21), Host(mouse(1, 3, 42, 28))]


def unicode_boundaries():
    # Exercise both ends of the Hangul arithmetic range and the boundaries
    # of adjacent three-byte scalar ranges outside the surrogate block.
    for name, sample in [
        ("three-min", "\u0800"), ("pre-surrogate", "\ud7ff"), ("post-surrogate", "\ue000"),
        ("hangul-first", "가"), ("hangul-first-trailing", "각"), ("hangul-last", "힣"),
        ("hangul-jamo-leading", "\u1100가"), ("hangul-jamo-final", "가\u11a8"),
        ("decomposed-hangul", "\u1100\u1161\u11a8"), ("hangul-extend", "갈\u0301"),
        ("indic-conjunct", "क्ष"), ("combining-kana", "は\u3099"), ("keycap", "3\ufe0f\u20e3"),
        ("flag-pair", "🇺🇸🇨🇦"), ("skin-tone", "👍🏽"), ("family", "👩\u200d👩\u200d👧"),
    ]:
        data = sample.encode()
        yield "Unicode", "unicode-edge-" + name, [
            (12, 3), b"\x1b[?2027hA", data[:1], data[1:], b"Z\x1b[6n"]
    for name, sample in [
        ("cjk-punct", "。"), ("fullwidth", "！"), ("katakana", "カ"), ("han", "字"),
        ("han-ext-a", "㐀"), ("gl-space", "\u3000"), ("box", "─"), ("kana", "ん"),
        ("hangul", "한"), ("currency", "€"), ("emoji", "🦀"), ("ideograph", "𠀀"),
        ("replacement", "\ufffd"), ("supplementary", "𝄞"), ("private", "\ue001"), ("latin", "é"),
    ]:
        yield "Grid, cursor, editing, and SGR", "repeat-edge-" + name, [
            (9, 3), "ab界".encode(), b"\r", sample.encode(), b"\x1b[2;1H\x1b[2b", b"\x1b[6n"]


def split_restores():
    restore = Host(b"V")
    for name, prefix, suffix in [
        ("hangul", "한".encode()[:2], "한".encode()[2:] + b"\x1b[b"),
        ("leading-jamo", "\u1100".encode(), "\u1161\u11a8".encode()),
        ("variation", "❤".encode(), "\ufe0f!".encode()),
        ("long-scalar", b"\xf0\x9f\x98", b"\x80!"),
        ("combining", b"e\xcc", b"\x81!"),
        ("two-byte", b"\xc2", b"\xa3!"),
        ("wide-repeat", "漢字\r\x1b[".encode(), b"2b"),
        ("space-repeat", b"last \r\x1b[2", b"bZ"),
        ("sgr-reset", b"\x1b[31mred\x1b[0", b"mnormal"),
        ("sgr-colons", b"\x1b[4:3;58:2::1:", b"2:3mU"),
        ("sgr-palette", b"\x1b[38;5;", b"123mX"),
        ("sgr-empty", b"\x1b[7mV\x1b[", b"mN"),
        ("ed-before", b"abc\r\ndef\x1b[1", b"JX"),
        ("el-after", b"abcdef\x1b[2G\x1b[", b"KX"),
        ("ech", b"abcdef\r\x1b[2", b"XX"),
        ("ich", b"abc\r\x1b[2", b"@Z"),
        ("dch", b"abc\r\x1b[2", b"PZ"),
        ("scroll-up", b"a\r\nb\r\nc\x1b[", b"S"),
        ("scroll-down", b"a\r\nb\r\nc\x1b[", b"T"),
        ("status", b"\x1b[5", b"nQ"),
        ("private-status", b"AB\x1b[?6", b"nQ"),
        ("shape", b"\x1b[4 ", b"qQ"),
        ("decrqm", b"\x1b[?25$", b"pQ"),
        ("decrqss", b"\x1bP$qm\x1b", b"\\Q"),
        ("title", b"\x1b]2;rat", b"ty\aQ"),
        ("mouse", b"\x1b[?1000;100", b"6h\x1b[?1006$p"),
        ("keyboard-push", b"\x1b[>3", b"1u\x1b[?u"),
        ("origin", b"\x1b[2;4r\x1b[?6", b"h\x1b[H!"),
        ("saved-style", b"\x1b[3mZ\x1b7\x1b[0m", b"\x1b8B"),
        ("alternate", b"main\x1b[?1049hALT", b"\x1b[?1049l!"),
        ("multi-tab", b"\x1b[3g\x1b[3G\x1bH\r", b"\t!"),
        ("synchronized", b"\x1b[?2026hraw", b"\x1b[?2026l!"),
    ]:
        yield "Session persistence", "split-restore-" + name, [
            (12, 4), b"\x1b[?2027h", prefix, restore, suffix, b"\x1b[6n"]


def input_round_trips():
    for name, code, mods, text, base in [
        ("tab", 64, 1, "\t", 0), ("escape", 120, 4, "", 0),
        ("return", 58, 2, "\r", 0), ("shift-letter", 20, 1, "A", 97),
        ("ctrl-letter", 22, 2, "c", 99), ("alt-digit", 7, 4, "1", 49),
        ("arrow", 78, 3, "", 0), ("keypad", 81, 0, "", 0),
        ("space", 63, 2, " ", 32), ("non-latin", 20, 0, "λ", 97),
        ("committed", 0, 0, "文字", 0), ("modifier", 60, 1, "", 0),
    ]:
        press, repeat, release = [Host(key(code, mods, text, base, a)) for a in (1, 2, 0)]
        yield "Kitty keyboard", "input-cycle-" + name, [
            press, b"\x1b[>31u", press, repeat, release, b"\x1b[<u", press]
    for mode in (1005, 1006, 1015, 1016):
        for name, x, y in [("origin", 0, 0), ("edge", 119, 79), ("outside", 121, 81)]:
            yield "Mouse wire format", f"mouse-cycle-{mode}-{name}", [
                (12, 4, 10, 20), f"\x1b[?1002;{mode}h".encode(), Host(mouse(0, 1, x, y)),
                Host(mouse(2, 1, x + 1, y + 1, held=True)), Host(mouse(1, 1, x, y)),
                f"\x1b[?{mode}l".encode(), Host(mouse(0, 1, x, y))]
    for name, raw in [("empty", b""), ("lf", b"\n"), ("cr", b"\r"),
                      ("nested", b"\x1b[200~a\x1b[201~"), ("null", b"a\0b"),
                      ("unicode", "漢字\n🦀".encode()), ("del", b"ab\x7f"), ("tab", b"\ta\tb")]:
        paste = Host(b"P" + raw)
        yield "Paste and focus", "focus-paste-" + name, [
            b"\x1b[?2004;1004h", Host(b"F\1"), paste, Host(b"F\0"), b"\x1b[?2004;1004l", paste]


def resize_and_mode_edges():
    for name, body in [
        ("ascii", b"abc\r\n" * 20), ("full", b"abcdefgh" * 20),
        ("wide", "ab界cd好".encode() * 12), ("pending", b"row\r\n" * 10 + b"12345678"),
        ("color", b"\x1b[42mabc\x1b[0m\r\n" * 10),
        ("combining", "e\u0301xy\r\n".encode() * 10),
        ("trailing-space", b"ab    \r\n" * 10), ("hard", b"12345678\r\n" * 10),
    ]:
        yield "Resize and history", "vertical-cycle-" + name, [
            (8, 4), body, (8, 2), (8, 8), (8, 4), b"!\x1b[6n"]
        yield "Resize and history", "width-cycle-" + name, [
            (8, 4), body, (6, 4), (12, 4), (8, 4), b"!\x1b[6n"]
    for mode in (1, 6, 7, 25, 45, 47, 69, 1000, 1002, 1003, 1004, 1006, 1007, 1049, 2004, 2026, 2027):
        prefix = f"\x1b[?{mode}".encode()
        query = prefix + b"$p"
        yield "ANSI and DEC transitions", f"mode-round-trip-{mode}", [
            b"abc", prefix + b"h", query, prefix + b"s", prefix + b"l", query,
            prefix + b"r", query, b"Z\x1b[6n"]


def mouse_encoding_cases():
    for mode in (0, 1005, 1006, 1015, 1016):
        enable = b"\x1b[?1002h" + (f"\x1b[?{mode}h".encode() if mode else b"")
        for button in range(1, 10):
            yield "Mouse wire format", f"button-{mode}-{button}", [
                (16, 4, 8, 16), enable, Host(mouse(0, button, 7, 15)),
                Host(mouse(2, button, 8, 16, mods=1, held=True)),
                Host(mouse(1, button, 8, 16)), b"\x1b[?1002l", Host(mouse(0, button, 7, 15))]
        for col in (95, 223, 224):
            # Cross the ASCII and byte encoding boundaries in a single drag.
            x = 10 * col
            yield "Mouse wire format", f"wire-limit-{mode}-{col}", [
                (226, 3, 10, 16), enable, Host(mouse(0, 1, x - 1, 15)),
                Host(mouse(2, 1, x, 16, held=True)), Host(mouse(1, 1, x, 16))]


def directional_selection_cases():
    feature = "Text extraction and selection"
    for name, text in [
        ("hard", b"ab cd\r\nef gh\r\nij kl"), ("soft", b"one two three four five"),
        ("wide", "a界b c\r\n漢字de\r\n字xyz".encode()),
        ("marks", "e\u0301 abc\r\nx y\u0301 z\r\nq rs".encode()),
    ]:
        for shape, rect in [("linear", 0), ("box", 1)]:
            for direction, a, b in [
                ("forward", (1, 0), (4, 2)), ("reverse", (4, 2), (1, 0)),
                ("diagonal", (4, 0), (1, 2)), ("up", (1, 2), (4, 0)),
            ]:
                yield feature, f"range-{name}-{shape}-{direction}", [
                    (8, 3), text, Host(bytes([84, *a, *b, rect])),
                    Host(bytes([79, *a, *b, rect, 3, 1, 0])),
                    Host(bytes([79, *a, *b, rect, 7, 2, 1]))]
        yield feature, "word-scan-" + name, [
            (8, 3), text, Host(b"w\7\2\0\0"), Host(b"w\0\0\7\2")]


def placement_edge_cases():
    for start in (1, 5, 8):
        for width in (1, 3, 4, 8):
            for rows in (1, 3):
                yield "Kitty graphics", f"advance-{start}-{width}-{rows}", [
                    (8, 4, 4, 8), f"\x1b[2;{start}H".encode(),
                    packet(f"a=T,i=7,s=2,v=2,c={width},r={rows}", b"RGBA" * 4),
                    "image", b"\x1b[6n", packet("a=d,d=i,i=7"), "image"]


def retained_history_cases():
    for name, line in [
        ("plain", b"abcd"), ("wide", "a界b".encode()), ("hard", b"0123456789ab"),
        ("styled", b"\x1b[4mword\x1b[0m"), ("wrapped", b"hello, world!"),
        ("marks", "A\u0301B\u0308".encode()), ("empty", b""), ("spaces", b" x  "),
    ]:
        for count in (32, 96, 128):
            body = b"start\r\n" + (line + b"\r\n") * count + b"end"
            yield "Resize and history", f"history-cycle-{name}-{count}", [
                (12, 6), body, (12, 2), (12, 12), (12, 4), (9, 4), (12, 6), b"\x1b[6n"]
            yield "Session persistence", f"history-restore-{name}-{count}", [
                (12, 6), body, (12, 3), Host(b"V"), (12, 8), b"\r\nnext", Host(b"V"), b"\x1b[6n"]


def negotiation_restore_cases():
    for mode in (1, 6, 7, 25, 67, 69, 1000, 1004, 1006, 1049, 2004, 2027):
        query = f"\x1b[?{mode}$p".encode()
        for flag in ("h", "l"):
            other = "h" if flag == "l" else "l"
            yield "Session persistence", f"mode-restore-{mode}-{flag}", [
                (12, 4), f"\x1b[?{mode}{flag}".encode(), query, Host(b"V"), query,
                f"\x1b[?{mode}{other}".encode(), Host(b"V"), query, b"a\x1b[6n"]


def palette_redraw_cases():
    for base in (30, 40, 90):
        for code in range(base, base + 8):
            pen = f"\x1b[{code}m".encode()
            for name, body, erase in [
                ("full", b"abcdefgh", b"\x1b[2K"),
                ("prefix", b"abc\x1b[2G", b"\x1b[1K"),
                ("tail", "a界bc\r".encode(), b"\x1b[2C\x1b[K"),
                ("wrap", b"123456789", b"\x1b[1A\x1b[2K"),
            ]:
                yield "Grid, cursor, editing, and SGR", f"palette-{code}-{name}", [
                    (8, 3), b"\x1b[1;4:3;48;5;12m", pen, body, erase, b"X\x1b[0mY\x1b[6n"]


def keyboard_negotiation_cases():
    # Keypad endpoints, extended function keys, left and right modifiers,
    # and layout-dependent control combinations.
    for code in (6, 15, 20, 45, 51, 52, 56, 57, 59, 60, 61, 62, 80, 89, 133, 145):
        for flags, mods in [(1, 2), (3, 1), (5, 4), (9, 8), (17, 0), (31, 15)]:
            events = [Host(key(code, mods, action=action)) for action in (1, 2, 0)]
            yield "Kitty keyboard", f"negotiate-key-{code}-{flags}", [
                events[0], f"\x1b[>{flags}u".encode(), *events, b"\x1b[<u", events[0]]


def height_transfer_cases():
    for name, line in [
        ("empty", b""), ("hard", b"0123456789abcdef"), ("soft", b"one two three four"),
        ("wide", "0123456789abcd界".encode()), ("cluster", "e\u0301界".encode()),
        ("indexed", b"\x1b[42mgreen\x1b[0m"), ("rgb", b"\x1b[38;2;1;2;3mRGB\x1b[0m"),
        ("link", b"\x1b]8;;https://example.org\aurl\x1b]8;;\a"),
    ]:
        for height in (1, 8, 15, 16, 17, 63, 64, 65):
            yield "Resize and history", f"transfer-{name}-{height}", [
                (16, 26), (line + b"\r\n") * 90 + b"last", (16, height),
                b"!\x1b[6n", (16, 40), (16, 26), b"\r\nagain"]


def nested_checkpoint_cases():
    for name, prefix, suffix in [
        ("color", b"\x1b[38;2;1;", b"2;3mX"), ("link", b"\x1b]8;;https://", b"example.org\aL\x1b]8;;\a"),
        ("wide", b"\xe7", b"\x95\x8c"), ("status", b"\x1b[?", b"6n"),
        ("underline", b"\x1b[4:", b"3mU"), ("title", b"\x1b]2;ti", b"tle\x1b\\"),
        ("capability", b"\x1bP+q54", b"63\x1b\\"), ("keyboard", b"\x1b[>3", b"1u\x1b[?u"),
    ]:
        for context, setup in [
            ("saved", b"ab\x1b7"), ("alternate", b"main\x1b[?1049halt"),
            ("history", b"row\r\n" * 16), ("margins", b"\x1b[2;4r\x1b[?6h"),
            ("style", b"\x1b[3;4;31mred"), ("insert", b"word\r\x1b[4h"),
            ("nowrap", b"\x1b[?7l12345678"), ("tabs", b"\x1b[3g\x1b[3G\x1bH\r"),
        ]:
            yield "Session persistence", f"nested-{context}-{name}", [
                (8, 4), setup, prefix, Host(b"V"), suffix, Host(b"V"), b"\tZ\x1b[6n"]


def cursor_report_cases():
    for direction in ("A", "B", "C", "D", "E", "F", "G", "d"):
        for distance in (0, 1, 4, 99):
            move = f"\x1b[{distance}{direction}".encode()
            yield "Device and mode reports", f"cursor-report-{direction}-{distance}", [
                (12, 6), b"\x1b[2;5r\x1b[?6h\x1b[3;5H", move, b"\x1b[6n\x1b[?6n",
                b"\x1b[?6l\x1b[3;5H", move, b"\x1b[6n"]


def paste_restore_cases():
    for name, data in [("crlf", b"a\r\nb"), ("escape", b"\x1b[0m"), ("wide", "界".encode()),
                       ("nul", b"a\0b"), ("lf", b"a\n"), ("tab", b"\t"), ("empty", b""),
                       ("nested", b"\x1b[200~X\x1b[201~")]:
        for focus in (0, 1):
            for bracket in (0, 1):
                modes = b"\x1b[?1004" + (b"h" if focus else b"l") + b"\x1b[?2004" + (b"h" if bracket else b"l")
                yield "Session persistence", f"paste-restore-{name}-{focus}-{bracket}", [
                    modes, Host(b"F\0"), Host(b"P" + data), Host(b"V"), Host(b"F\1"), Host(b"P" + data)]


def viewport_boundary_cases():
    body = b"".join(f"{n:03d} example\r\n".encode() for n in range(145))
    for rows in (1, 2, 63, 64, 65, 127, 128, 129):
        for name, enter, leave in [
            ("direct", b"!", b"\r\nend"), ("saved", b"\x1b7", b"\x1b8"),
            ("alternate", b"\x1b[?1049halt", b"\x1b[?1049l"),
            ("margins", b"\x1b[2;6r", b"\x1b[r"), ("origin", b"\x1b[?6h", b"\x1b[?6l"),
            ("pending", b"0123456789ab", b"X"), ("wide", "界".encode(), b"\bY"),
            ("top", b"\x1b[H", b"\x1bM"),
        ]:
            yield "Resize and history", f"viewport-{name}-{rows}", [
                (12, 8), body, enter, (12, rows), (12, 8), leave, b"Z\x1b[6n"]
        for width in (5, 6, 7, 8, 9, 10, 11, 12):
            yield "Session persistence", f"viewport-resume-{width}-{rows}", [
                (width, 6), b"0123456789abc\r\n" * 18, b"\x1b[?1049hA",
                (width, rows), Host(b"V"), (width, 6), b"\x1b[?1049l",
                b"\x1b[3;", Host(b"V"), b"1HZ\x1b[6n"]


def cropped_image_cases():
    pixels = bytes(range(256))
    for x in range(8):
        for y in range(8):
            crop = f"x={x},y={y},w={8-x},h={8-y}"
            yield "Kitty graphics", f"source-crop-{x}-{y}", [
                (8, 4, 2, 4), b"\x1b[2;3H",
                packet(f"a=T,i=7,s=8,v=8,C=1,{crop}", pixels), "image",
                (8, 4, 4, 8), "image", packet("a=d,d=i,i=7"), "image"]


def wrap_boundary_cases():
    for pad in range(8):
        prefix = b"." * pad
        for name, base, suffix in [
            ("combining", "e", "\u0301"), ("flag", "🇺", "🇸"), ("skin", "👋", "🏿"),
            ("ideograph", "界", "字"), ("keycap", "7", "\ufe0f\u20e3"),
            ("join", "👩", "\u200d💻"), ("heart", "❤", "\ufe0f"), ("hangul", "ᄀ", "ᅡ"),
        ]:
            yield "Unicode", f"boundary-{name}-{pad}", [
                (8, 3), b"\x1b[?2027h" + prefix, base.encode(), suffix.encode(), b"!\x1b[6n"]
        for needle in (b"word", b"WORD", b"ord", b"wordX", b"Xwo", b"d\nw", b"dwo", b"wordword"):
            slug = needle.replace(b"\n", b"-lf-").decode()
            yield "Search", f"boundary-search-{slug}-{pad}", [
                (8, 3), prefix + b"wordXword\r\nwordword", Host(b"S" + needle),
                b"\r\n1\r\n2\r\n3", Host(b"H" + needle), (8, 7), Host(b"S" + needle)]


def stacked_mode_cases():
    for mode in (1, 6, 7, 25, 67, 1004, 2004, 2027):
        control = f"\x1b[?{mode}".encode()
        query = control + b"$p"
        for state in (b"h", b"l"):
            other = b"l" if state == b"h" else b"h"
            for screen in (47, 1047, 1048, 1049):
                switch = f"\x1b[?{screen}".encode()
                yield "ANSI and DEC transitions", f"restore-{mode}-{state.decode()}-{screen}", [
                    (8, 4), control + state, control + b"s", switch + b"h", control + other,
                    query, switch + b"l", query, control + b"r", query, b"a\x1b[6n"]
    for depth in (1, 2, 3, 7, 8, 9, 15, 16):
        pushes = b"".join(f"\x1b[>{i}u".encode() for i in range(1, depth + 1))
        for count in (1, 2, 3, 7, 8, 9, 15, 16):
            event = Host(key(78, 2))
            yield "Kitty keyboard", f"stack-depth-{depth}-pop-{count}", [
                pushes, b"\x1b[?u", event, f"\x1b[<{count}u".encode(), b"\x1b[?u",
                event, b"\x1b[<u\x1b[?u", event]


def parser_offset_cases():
    for name, command in [
        ("palette", b"\x1b]4;1;#112233\x1b\\"), ("clipboard", b"\x1b]52;c;SGVsbG8=\x07"),
        ("link", b"\x1b]8;id=x;https://example.org\x07X\x1b]8;;\x07"),
        ("title", b"\x1b]2;Ratty\x1b\\"), ("query", b"\x1bP+q544e\x1b\\"),
        ("prompt", b"\x1b]133;A;cl=m\x07"), ("rgb", b"\x1b[38;2;1;2;3m!"),
        ("underline", b"\x1b[4:3;58:5:10mU"),
    ]:
        for end in range(1, 9):
            yield "Session persistence", f"parser-offset-{name}-{end}", [
                (10, 3), b"AB", command[:-end], Host(b"V"), command[-end:], b"Z\x1b[6n"]


def anchored_image_cases():
    for col in range(1, 9):
        for row in range(1, 5):
            for height in (1, 3):
                yield "Kitty graphics", f"anchor-scroll-{col}-{row}-{height}", [
                    (8, 4, 4, 8), f"\x1b[{row};{col}H".encode(),
                    packet("a=T,i=7,p=1,C=1,s=2,v=2,c=2,r=1", b"RGBA" * 4),
                    packet(f"a=p,i=7,p=2,C=1,c=1,r={height}"), "image",
                    b"\x1b[4;1H\n", "image", packet("a=d,d=i,i=7,p=1"), "image"]


def row_selection_cases():
    for a in range(8):
        for b in range(8):
            select = bytes([84, a, 0, b, 2])
            yield "Text extraction and selection", f"clipped-selection-{a}-{b}", [
                (8, 4), "a界bcd界efg\r\nxy界z123".encode(), Host(select + b"\0"),
                Host(select + b"\1"), b"\x1b[2;1H\x1b[2K", Host(select + b"\0")]


def scroll_report_cases():
    for width in (4, 5, 6, 7, 8, 9, 10, 11):
        for height in (1, 2, 3, 5, 8, 13, 21, 34):
            yield "Resize and history", f"scroll-report-{width}-{height}", [
                (width, 4, 8, 16), b"0123456789\r\n" * 40 + b"!", b"\x1b[?2048h",
                (width, height, 4, 12), b"\x1b[2b\x1b[6n", (width, 4, 8, 16),
                b"\x1b[?2048l", (width + 1, 6, 8, 16), b"\x1b[6n"]


def restored_input_cases():
    for flags in (0, 1, 2, 3, 5, 8, 16, 31):
        for code in (20, 58, 59, 75, 78, 81, 133, 145):
            event = Host(key(code, 3))
            yield "Session persistence", f"hidden-keyboard-{flags}-{code}", [
                (8, 4), f"\x1b[>{flags}u".encode(), event, b"\x1b[?1049h\x1b[>9u",
                Host(b"V"), event, b"\x1b[?1049l", Host(b"V"), event, b"\x1b[<u", event]
    for mode in (1, 6, 7, 25, 67, 1004, 2004, 2027):
        for width in range(3, 11):
            yield "Session persistence", f"saved-mode-resize-{mode}-{width}", [
                (width, 5), f"\x1b[?{mode}h\x1b[?{mode}s".encode(), b"abcdef\r\n" * 6,
                b"\x1b[?1049h", f"\x1b[?{mode}l".encode(), (width, 3), Host(b"V"),
                b"\x1b[?1049l", f"\x1b[?{mode}$p\x1b[?{mode}r".encode(),
                Host(b"V"), f"\x1b[?{mode}$p".encode(), b"Z\x1b[6n"]


def attribute_report_cases():
    for variant in range(8):
        for index in (0, 1, 7, 8, 15, 16, 127, 255):
            yield "Grid, cursor, editing, and SGR", f"underline-report-{variant}-{index}", [
                (12, 3), f"\x1b[4:{variant};58:5:{index}mA".encode(), b"\x1bP$qm\x1b\\",
                b"\x1b7\x1b[24;59mB", b"\x1b8C", b"\x1bP$qm\x1b\\", b"\x1b[0mD"]
    for fg in range(30, 38):
        for bg in range(100, 108):
            yield "Grid, cursor, editing, and SGR", f"reverse-palette-{fg}-{bg}", [
                (8, 3), f"\x1b[{fg};{bg}mA\x1b[7mB".encode(), b"\x1bP$qm\x1b\\",
                b"\x1b[27mC\x1b[K", b"\x1b[39mD\x1b[49mE", b"\x1bP$qm\x1b\\"]


def pointer_transition_cases():
    for tracking in (9, 1000, 1002, 1003):
        for wire in (1005, 1006, 1015, 1016):
            for button in (1, 2, 4, 5):
                press = Host(mouse(0, button, 14, 31))
                drag = Host(mouse(2, button, 15, 32, held=True))
                yield "Mouse wire format", f"switch-wire-{tracking}-{wire}-{button}", [
                    (12, 6, 5, 8), f"\x1b[?{tracking};{wire}h".encode(), press, drag,
                    f"\x1b[?{wire}l".encode(), drag, Host(mouse(1, button, 16, 32)),
                    f"\x1b[?{tracking}l".encode(), press]


def short_line_cases():
    for width in (1, 2, 3, 4, 7, 8, 15, 16):
        for height in (1, 2, 3, 4, 5, 8, 16, 26):
            for blank in (False, True):
                row = b"ok\r\n" + (b"\r\n" if blank else b"ab\r\n")
                yield "Resize and history", f"line-cycle-{width}-{height}-{int(blank)}", [
                    (width, height), row * 16, b"\x1b[2b\x1b[6n", (width, height + 2),
                    b"X\r", b"\nY", (width, height), b"\x1b[6n"]


def resize_checkpoint_cases():
    for width in range(4, 12):
        for height in (1, 2, 4, 8, 15, 16, 31, 32):
            for saved in (False, True):
                save, restore = (b"\x1b7", b"\x1b8") if saved else (b"\x1b[6n", b"\x1b[6n")
                yield "Session persistence", f"height-checkpoint-{width}-{height}-{int(saved)}", [
                    (width, 6), b"row\r\n" * 40 + b"X", save, (width, height), Host(b"V"),
                    b"\x1b[6n", (width, 6), restore, b"Z\x1b[6n"]


def split_attribute_cases():
    for code in (38, 48, 58, 4):
        for color in (0, 1, 7, 8, 15, 16, 127, 255):
            field = f"{code}:5:{color}" if code != 4 else f"4:{color}"
            data = f"\x1b[1;{field}m".encode()
            for split in (2, 4, 6, len(data) - 1):
                yield "Session persistence", f"split-style-{code}-{color}-{split}", [
                    (9, 3), b"ab", data[:split], Host(b"V"), data[split:] + b"C",
                    b"\x1bP$qm\x1b\\", b"\x1b[0mD"]


def clipboard_focus_cases():
    for byte in (0, 3, 5, 7, 8, 9, 10, 13, 15, 17, 19, 21, 23, 26, 27, 127):
        for mode in (1004, 2004, 2026, 2031):
            for bracketed in (False, True):
                paste = Host(b"Pleft" + bytes([byte]) + b"right\r\n")
                yield "Paste and focus", f"paste-toggle-{byte}-{mode}-{int(bracketed)}", [
                    b"\x1b[?2004h" if bracketed else b"\x1b[?2004l", paste,
                    f"\x1b[?{mode}h".encode(), Host(b"F\0"), paste,
                    f"\x1b[?{mode}l".encode(), Host(b"F\1"), paste]


def modifier_release_cases():
    for flags in (1, 2, 3, 4, 8, 16, 27, 31):
        for mods in range(16):
            events = [Host(key(20, mods, "A", 97, action, mods & 1)) for action in (1, 2, 0)]
            yield "Kitty keyboard", f"release-mods-{flags}-{mods}", [
                f"\x1b[>{flags}u".encode(), *events, b"\x1b[=3;2u", *events, b"\x1b[<u", events[0]]


def clipped_pointer_cases():
    for tracking in (9, 1000, 1002, 1003):
        for wire in (1005, 1006, 1015, 1016):
            for pos in (-1, 0, 4, 5, 19, 20, 39, 40):
                drag = Host(mouse(2, 1, pos, 20, 5, held=True))
                yield "Mouse tracking", f"resize-drag-{tracking}-{wire}-{pos}", [
                    (8, 4, 5, 8), f"\x1b[?{tracking};{wire}h".encode(),
                    Host(mouse(0, 1, 2, 2)), drag, (4, 5, 5, 4), drag,
                    Host(mouse(1, 1, pos, 20)), Host(b"m"), drag]


def line_edit_cases():
    for op in ("@", "P", "X", "K", "L", "M", "S", "T"):
        for count in (0, 1, 2, 9):
            for column in (1, 2, 4, 8):
                yield "Grid, cursor, editing, and SGR", f"edit-margin-{op}-{count}-{column}", [
                    (8, 5), b"01234567\r\n" * 4, b"\x1b[2;4r\x1b[44m",
                    f"\x1b[3;{column}H\x1b[{count}{op}".encode(), b"\x1b[0mZ\x1b[6n",
                    b"\x1b[r\x1b[5;8HX\r\n"]


def shared_anchor_cases():
    for column in range(1, 9):
        for rows in (1, 2, 3, 4):
            for offset in (0, 1, 3, 7):
                yield "Kitty graphics", f"shared-anchor-{column}-{rows}-{offset}", [
                    (8, 4, 8, 8), f"\x1b[3;{column}H".encode(),
                    packet(f"a=T,i=7,p=1,C=1,s=2,v=2,c=1,r={rows},X={offset}", b"RGBA" * 4),
                    packet("a=p,i=7,p=2,C=1,c=2,r=2"), "image", (8, 2, 8, 8), "image",
                    (8, 5, 8, 8), "image", packet("a=d,d=i,i=7,p=2"), "image"]


def resize_chain_cases():
    for feature, name, prefix, suffix in resize_chains():
        yield feature, name, prefix + suffix
        yield "Session persistence", f"resume-{name}", prefix + [Host(b"V")] + suffix


def resize_chains():
    for width in (6, 8, 11, 15):
        for height in (3, 4, 6, 8):
            for delta in (1, 2, 3, 4):
                for glyph in ("x", "界", "e\u0301", "🦀"):
                    name = f"reflow-chain-{width}-{height}-{delta}-{ord(glyph[0])}"
                    line = "".join(f"{i:02}{glyph}" for i in range(16))
                    prefix = [(width, height), line.encode(), (width - delta, height + 1)]
                    suffix = [(width + delta, height - 1), b"X", (width, height), b"Y\x1b[6n"]
                    yield "Resize and history", name, prefix, suffix

    for width in (6, 9, 12, 16):
        for gap in range(4):
            for mode in ("h", "l"):
                for i, (base, tail) in enumerate([
                    ("a", "\u0308"), ("界", "\u0301"), ("❤", "\ufe0f"), ("⚡", "\ufe0e"),
                    ("👩", "\u200d🚀"), ("🇨", "🇦"), ("👏", "🏾"), ("2", "\ufe0f\u20e3"),
                ]):
                    name = f"cluster-switch-{width}-{gap}-{mode}-{i}"
                    switch = b"\x1b[?2027l" if mode == "h" else b"\x1b[?2027h"
                    prefix = [(width, 4), f"\x1b[?2027{mode}".encode(), b"x" * (width - gap), base.encode()]
                    suffix = [switch, tail.encode(), b"Z\x1b[6n", (width + 2, 5), b"\x1b[6n"]
                    yield "Unicode", name, prefix, suffix

    for width in (6, 8, 12, 16):
        for height in (3, 5, 7, 9):
            for count in (1, 3, 8, 16):
                for lines in (12, 24, 40, 64):
                    name = f"history-clear-{width}-{height}-{count}-{lines}"
                    body = "".join(f"{i:02}界\r\n" for i in range(lines))
                    prefix = [(width, height), body.encode(), (width, height + count)]
                    suffix = [(width, height), b"\x1b[3J", (width, height + 1), b"X\x1b[6n"]
                    yield "Resize and history", name, prefix, suffix

    for width in (6, 8, 10, 12):
        for height in (5, 6, 7, 8):
            for origin in ("h", "l"):
                for wrap in ("h", "l"):
                    for row in (1, 2, 3, 4):
                        name = f"margin-cycle-{width}-{height}-{origin}-{wrap}-{row}"
                        modes = f"\x1b[2;{height - 1}r\x1b[?6{origin}\x1b[?7{wrap}"
                        prefix = [(width, height), modes.encode(), f"\x1b[{row};{width}HAB".encode()]
                        suffix = [b"\x1b[6n", (width, height + 1), b"\x1b[?6$p\x1b[?7$p",
                                  b"\x1b[?6l\x1b[?7h", b"Z\x1b[6n"]
                        yield "ANSI and DEC transitions", name, prefix, suffix


def reflow_checkpoint_cases():
    # Keep the live and restored request streams identical after the checkpoint.
    for feature, name, prefix, suffix in reflow_edits():
        yield feature, name, prefix + suffix
        yield "Session persistence", f"resume-{name}", prefix + [Host(b"V")] + suffix


def reflow_edits():
    for width in (5, 7, 10, 13):
        for height in (3, 4, 6, 8):
            for delta in (-2, -1, 1, 2):
                for glyph in ("A", "界", "e\u0301", "🦀"):
                    name = f"reflow-run-{width}-{height}-{delta}-{ord(glyph[0])}"
                    line = "".join(f"{i:02}{glyph}" for i in range(18))
                    prefix = [(width, height), line.encode(), (width + delta, height)]
                    suffix = [b"Z\x1b[6n", (width, height), b"\r\nend", b"\x1b[6n"]
                    yield "Resize and history", name, prefix, suffix

    for width in (5, 8, 12, 16):
        for gap in range(4):
            for mode in ("h", "l"):
                for i, (base, tail) in enumerate([
                    ("e", "\u0301"), ("界", "\u0308"), ("❤", "\ufe0f"), ("⚡", "\ufe0e"),
                    ("👩", "\u200d💻"), ("🇺", "🇸"), ("👍", "🏽"), ("1", "\ufe0f\u20e3"),
                ]):
                    name = f"cluster-edge-{width}-{gap}-{mode}-{i}"
                    prefix = [(width, 4), f"\x1b[?2027{mode}".encode(), b"x" * (width - gap), base.encode()]
                    suffix = [tail.encode(), b"\x1b[6n", (width + 1, 4), b"!\x1b[6n"]
                    yield "Unicode", name, prefix, suffix

    for width in (6, 8, 10, 12):
        for delta in (-2, -1, 1, 2):
            for col in range(4):
                for glyph in ("a", "界", "e\u0301", "🦀"):
                    name = f"select-reflow-{width}-{delta}-{col}-{ord(glyph[0])}"
                    line = "x" * (width - 1) + glyph + "abcd" + glyph
                    prefix = [(width, 5), line.encode(), (width + delta, 5)]
                    selection = Host(bytes([84, col, 0, 3, 1, 0]))
                    suffix = [selection, (width, 5), selection, b"\x1b[6n"]
                    yield "Text extraction and selection", name, prefix, suffix

    for mode in (47, 1049):
        for cols in (5, 6, 9, 12):
            for rows in (3, 4, 5, 8):
                for delta in (-1, 1):
                    for y in (1, 2, 3, 4):
                        name = f"hidden-reflow-{mode}-{cols}-{rows}-{delta}-{y}"
                        prefix = [(cols, rows), b"primary text\r\n" * 5,
                                  f"\x1b[{y};2H\x1b[?{mode}hALT".encode(), (cols + delta, rows)]
                        suffix = [(cols + delta, rows + 1), f"\x1b[?{mode}l\x1b[6n".encode(),
                                  (cols, rows), b"X\x1b[6n"]
                        yield "Screen switching", name, prefix, suffix


def width_then_height_cases():
    for cols in (5, 6, 9, 12):
        for rows in (3, 4, 5, 7):
            for delta in (-1, 1):
                for direction in (-1, 1):
                    for glyph in ("A", "界", "e\u0301", "⚡"):
                        name = f"width-height-{cols}-{rows}-{delta}-{direction}-{ord(glyph[0])}"
                        lines = "".join(f"{n:02}{glyph}\r\n" for n in range(12))
                        width = cols + delta
                        prefix = [(cols, rows), lines.encode(), (width, rows), (width, rows + direction)]
                        suffix = [b"\x1b[6nX", (width, rows), (cols, rows), b"\x1b[6n"]
                        yield "Resize and history", name, prefix + suffix
                        yield "Session persistence", f"resume-{name}", prefix + [Host(b"V")] + suffix


def scroll_then_drag_cases():
    for top in (1, 2, 3, 4):
        for bottom in (5, 6, 7, 8):
            for count in (1, 2, 3, 8):
                for op in ("S", "T", "L", "M"):
                    name = f"scroll-drag-{top}-{bottom}-{count}-{op}"
                    prefix = [(6, 8), b"0\r\n1\r\n2\r\n3\r\n4\r\n5\r\n6\r\n7",
                              f"\x1b[{top};{bottom}r\x1b[{top};1H\x1b[{count}{op}".encode(),
                              b"\x1b[8;1H!", (6, 7)]
                    suffix = [(6, 8), b"\x1b[6n", (6, 9), b"\x1b[6n"]
                    yield "Grid, cursor, editing, and SGR", name, prefix + suffix
                    yield "Session persistence", f"resume-{name}", prefix + [Host(b"V")] + suffix


def styled_retype_cases():
    for col in (1, 11, 12, 13, 16, 17, 23, 24):
        for glyph in ("M", "界", "e\u0301", "🦀"):
            for style in ("1", "3", "1;3", "7"):
                for step in (1, 2):
                    name = f"retype-{col}-{ord(glyph[0])}-{style}-{step}"
                    prefix = [(28, 3), b"abcdefghijklmnopqrstuvwxyz",
                              f"\x1b[{col}G\x1b[{style}m{glyph}".encode()]
                    suffix = [f"\x1b[{step}D\x1b[m{glyph}".encode(), b"\x1b[K", b"\x1b[6n"]
                    yield "Grid, cursor, editing, and SGR", name, prefix + suffix
                    yield "Session persistence", f"resume-{name}", prefix + [Host(b"V")] + suffix


def layer_drag_cases():
    for row in (1, 2, 3, 4):
        for col in (1, 2, 7, 8):
            for cell in (4, 8, 12, 16):
                for height in (2, 3, 5, 6):
                    yield "Kitty graphics", f"layer-drag-{row}-{col}-{cell}-{height}", [
                        (8, 4, 8, 16), f"\x1b[{row};{col}H".encode(),
                        packet("a=T,i=7,p=1,C=1,s=2,v=2,c=2,r=2", b"RGBA" * 4),
                        "image", (8, height, 8, cell), "image", (8, 4, 8, 16), "image"]


def keyboard_event_stack_cases():
    for flags in (0, 1, 2, 3, 8, 10, 16, 31):
        for code in (6, 20, 45, 51, 52, 53, 55, 68):
            for action in (0, 2):
                for mods in (0, 5):
                    event = Host(key(code, mods, action=action))
                    yield "Kitty keyboard", f"event-stack-{flags}-{code}-{action}-{mods}", [
                        b"\x1b[>10u", event, f"\x1b[>{flags}u\x1b[?u".encode(), event,
                        b"\x1b[<u\x1b[?u", event]


def drag_resize_cases():
    for cols in (4, 7):
        for rows in (3, 4, 7, 8):
            for direction in (-1, 1):
                for saved in (1, rows):
                    for col in (1, cols):
                        for glyph in ("A", "界", "e\u0301", "🦀"):
                            name = f"drag-{cols}-{rows}-{direction}-{saved}-{col}-{ord(glyph[0])}"
                            lines = "".join(f"{i}{glyph}\r\n" for i in range(10))
                            prefix = [(cols, rows), lines.encode(),
                                      f"\x1b[{saved};{col}HX\x1b7\x1b[{rows};1H".encode(),
                                      (cols, rows + direction), (cols, rows)]
                            suffix = [(cols, rows - direction), (cols, rows), b"\x1b8\x1b[6nZ", b"\x1b[6n"]
                            yield "Resize and history", name, prefix + suffix
                            yield "Session persistence", f"resume-{name}", prefix + [Host(b"V")] + suffix


def footer_motion_cases():
    for bottom in range(2, 6):
        for count in (1, 2, 4, 8):
            for op in ("S", "T", "M", "L"):
                for origin in ("h", "l"):
                    for bg in (42, 49):
                        name = f"footer-motion-{bottom}-{count}-{op}-{origin}-{bg}"
                        prefix = [(6, 6), b"A\r\nB\r\nC\r\nD\r\nE\r\nF",
                                  f"\x1b[1;{bottom}r\x1b[?6{origin}\x1b[{bg}m\x1b[{count}{op}".encode()]
                        suffix = [f"\x1b[{bottom};1H".encode(), b"\x1bD\x1b[6n", b"\x1b[r", (6, 10)]
                        yield "Grid, cursor, editing, and SGR", name, prefix + suffix
                        yield "Session persistence", f"resume-{name}", prefix + [Host(b"V")] + suffix


def editor_span_cases():
    for col in (1, 11, 12, 13, 16, 17, 23, 24):
        for glyph in ("x", "e\u0301", "界", "⚡"):
            for count in (1, 2):
                for op in ("@", "X", "P", "K"):
                    name = f"edit-span-{col}-{ord(glyph[0])}-{count}-{op}"
                    prefix = [(28, 3), b"abcdefghijklmnopqrstuvwxyz",
                              f"\x1b[{col}G\x1b[35m{glyph}\x1b[m\x1b[{col}G".encode()]
                    suffix = [f"\x1b[{count}{op}".encode(), b"\x1b[6n", b"Z\x1b[6n"]
                    yield "Grid, cursor, editing, and SGR", name, prefix + suffix
                    yield "Session persistence", f"resume-{name}", prefix + [Host(b"V")] + suffix


def layer_metric_cases():
    for row in (1, 2, 3, 4):
        for col in (1, 2, 7, 8):
            for z in (-2, -1, 0, 1):
                for cell in (2, 4, 8, 16):
                    yield "Kitty graphics", f"layer-metric-{row}-{col}-{z}-{cell}", [
                        (8, 4, 8, 16), f"\x1b[{row};{col}H".encode(),
                        packet(f"a=T,i=7,p=1,C=1,s=2,v=2,c=2,r=1,z={z}", b"RGBA" * 4),
                        "image", (8, 4, cell, 9), "image", packet("a=d,d=i,i=7,p=1"), "image"]


def keyboard_stack_edit_cases():
    for flags in (0, 1, 2, 3, 4, 8, 16, 31):
        for code in (6, 20, 45, 51, 52, 53, 55, 68):
            for action in (1, 2):
                for pop in (1, 2):
                    event = Host(key(code, 5))
                    yield "Kitty keyboard", f"stack-edit-{flags}-{code}-{action}-{pop}", [
                        b"\x1b[>3u", f"\x1b[>{flags}u".encode(), event,
                        f"\x1b[=9;{action}u\x1b[?u".encode(), event,
                        f"\x1b[<{pop}u\x1b[?u".encode(), event]


def bulk_height_cases():
    # Number every row so a permutation is visible even after restoring.
    lines = b"".join(f"{i:02d}\r\n".encode() for i in range(48))
    for old in (4, 5, 7, 8):
        for new in (old + 2, 2 * old - 1, 2 * old, 2 * old + 1):
            for saved in (1, old):
                for col in (1, 6):
                    for final in (1, old):
                        name = f"bulk-{old}-{new}-{saved}-{col}-{final}"
                        prefix = [(6, old), lines, f"\x1b[{saved};{col}HX\x1b7\x1b[{old};1H".encode(),
                                  (6, new)]
                        suffix = [(6, final), b"\x1b8\x1b[6nY", (6, old + 1), b"\x1b[6n"]
                        yield "Resize and history", name, prefix + suffix
                        yield "Session persistence", f"resume-{name}", prefix + [Host(b"V")] + suffix


def overwrite_glyph_cases():
    for column in range(1, 9):
        for row in (1, 4):
            for glyph in ("界", "e\u0301", "中", "🦀"):
                for command in ("X", "P"):
                    name = f"overwrite-{column}-{row}-{ord(glyph[0])}-{command}"
                    prefix = [(8, 4), f"\x1b[{row};1Hab{glyph}def\x1b[{row};{column}H".encode()]
                    suffix = [f"\x1b[{command}".encode(), b"\x1b[6n", b"\x1b[33mZ\x1b[0m"]
                    yield "Grid, cursor, editing, and SGR", name, prefix + suffix
                    yield "Session persistence", f"resume-{name}", prefix + [Host(b"V")] + suffix


def layer_replacement_cases():
    for row in range(1, 5):
        for col in range(1, 9):
            for z in (-2, -1, 0, 1):
                yield "Kitty graphics", f"move-layer-{row}-{col}-{z}", [
                    (8, 4, 8, 16), packet(f"a=T,i=7,p=1,C=1,s=2,v=2,c=2,r=1,z={z}", b"RGBA" * 4),
                    "image", f"\x1b[{row};{col}H".encode(),
                    packet(f"a=p,i=7,p=1,C=1,c=1,r=2,z={1-z}"), "image",
                    packet("a=d,d=i,i=7,p=1"), "image"]


def key_stack_screen_cases():
    for flags in (0, 1, 2, 3, 4, 8, 16, 31):
        for code in (51, 56, 68, 73, 78, 88, 95, 107):
            for mode in (47, 1049):
                event = Host(key(code, 5))
                yield "Kitty keyboard", f"stack-screen-{flags}-{code}-{mode}", [
                    (8, 4), f"\x1b[>{flags}u".encode(), event, f"\x1b[?{mode}h".encode(),
                    b"\x1b[>9u", event, b"\x1b[<u", f"\x1b[?{mode}l\x1b[?u".encode(),
                    event, b"\x1b[<u", event]


def scroll_region_edit_cases():
    for top in range(1, 5):
        for bottom in range(5, 9):
            for op in ("L", "M", "S", "T"):
                for origin in ("h", "l"):
                    name = f"region-edit-{top}-{bottom}-{op}-{origin}"
                    prefix = [(8, 8), b"1\r\n2\r\n3\r\n4\r\n5\r\n6\r\n7\r\n8",
                              f"\x1b[{top};{bottom}r\x1b[?6{origin}\x1b[2;2H".encode()]
                    suffix = [f"\x1b[2{op}".encode(), b"\x1b[6n", b"\x1b[?6l\x1b[rZ"]
                    yield "Grid, cursor, editing, and SGR", name, prefix + suffix
                    yield "Session persistence", f"resume-{name}", prefix + [Host(b"V")] + suffix


def standalone_style_cases():
    for code in (*range(30, 38), *range(40, 48), *range(90, 98), 0, 38, 39, 48, 49, 98, 100, 107):
        for width in (2, 4, 6, 8):
            name = f"standalone-{code}-{width}"
            prefix = [(width, 3), b"\x1b[1;4;48;5;5m" + b"x" * width]
            style = f"\x1b[{code}m".encode()
            suffix = [b"\x1b[2b", b"\r\x1b[2Kok\x1b[0m", b"\x1b[6n"]
            yield "Grid, cursor, editing, and SGR", name, prefix + [style] + suffix
            yield "Session persistence", f"resume-{name}", prefix + [
                style[:-1], Host(b"V"), style[-1:]] + suffix


def destructive_backspace_cases():
    for column in range(1, 9):
        for row in range(1, 5):
            for mode in ("?45h", "?1045h", "?7l", "4h"):
                name = f"backspace-{row}-{column}-{mode}"
                prefix = [(8, 4), b"abcdefgh\r\n" * 4, f"\x1b[{row};{column}H\x1b[{mode}".encode()]
                suffix = [b"\x1b[2b\x1b[6n", b"\r\n\x1b[K", b"Z\x1b[6n"]
                yield "Grid, cursor, editing, and SGR", name, prefix + [b"\x08 \x08"] + suffix
                yield "Session persistence", f"resume-{name}", prefix + [
                    b"\x08 ", Host(b"V"), b"\x08"] + suffix


def step_height_cases():
    for width in (3, 4, 7, 8):
        for row in range(1, 9):
            for first in (7, 9):
                for column in (1, width):
                    name = f"step-height-{width}-{row}-{column}-{first}"
                    prefix = [(width, 8), b"ab\r\n" * 32,
                              f"\x1b[{row};{column}HX\x1b7\x1b[8;1H".encode(), (width, first)]
                    suffix = [(width, 8), (width, 16 - first), b"\x1b8\x1b[6n", b"!\x1b[6n"]
                    yield "Resize and history", name, prefix + suffix
                    yield "Session persistence", f"resume-{name}", prefix + [Host(b"V")] + suffix


def editor_key_cases():
    for code in (6, 20, 45, 51, 52, 53, 55, 68, 69, 70, 74, 80, 89, 108, 121, 133):
        for flags in (0, 1, 2, 3, 4, 8, 16, 31):
            event = Host(key(code, 3))
            yield "Kitty keyboard", f"edit-flags-{code}-{flags}", [
                b"\x1b[>2u", f"\x1b[={flags};2u".encode(), event, b"\x1b[?u",
                f"\x1b[={flags};3u".encode(), event, b"\x1b[?u\x1b[<u"]


def pointer_redraw_cases():
    for wire in (1005, 1006, 1015, 1016):
        for column in range(8):
            for row in range(4):
                drag = Host(mouse(2, 1, column * 8 + 1, row * 16 + 2, held=True))
                yield "Mouse tracking", f"mouse-redraw-{wire}-{column}-{row}", [
                    (8, 4, 8, 16), f"\x1b[?1002;{wire}h".encode(), drag, drag,
                    b"\r\x1b[2K\x1b[36mworking\x1b[0m", drag, (8, 5, 8, 16), drag]


def saved_height_cases():
    for row in range(1, 9):
        for height in (1, 2, 4, 7, 9, 12, 16, 24):
            for column in (2, 8):
                name = f"saved-height-{row}-{height}-{column}"
                prefix = [(8, 8), b"row\r\n" * 36,
                          f"\x1b[{row};{column}HX\x1b7\x1b[8;1H".encode(), (8, height)]
                tail = [b"\x1b8\x1b[6n", b"Y", (8, 8), b"\x1b[6n"]
                yield "Resize and history", name, prefix + tail
                yield "Session persistence", f"resume-{name}", prefix + [Host(b"V")] + tail


def visibility_input_cases():
    for width in range(4, 12):
        for row in (1, 4):
            for mode in ("4h", "4l", "?7l", "?7h"):
                for op in "hl":
                    name = f"visible-input-{width}-{row}-{mode}-{op}"
                    prefix = [(width, 4), f"\x1b[{row};{width}H!\x1b[{mode}".encode()]
                    frame = f"\x1b[?25lZ\x1b[?25{op}".encode()
                    tail = [b"\x1b[2b", b"\x1b[?25$p\x1b[6n"]
                    yield "Grid, cursor, editing, and SGR", name, prefix + [frame] + tail
                    yield "Session persistence", f"resume-{name}", prefix + [
                        frame[:7], Host(b"V"), frame[7:]] + tail


def mouse_resize_cases():
    for wire in (1005, 1006, 1015, 1016):
        for height in (1, 3, 5, 8):
            for mods in range(8):
                yield "Mouse wire format", f"pointer-height-{wire}-{height}-{mods}", [
                    (8, 4, 8, 16), f"\x1b[?1003;{wire}h".encode(),
                    Host(mouse(0, 1, 56, 60, mods)), (8, height, 9, 12),
                    Host(mouse(2, 1, 56, 60, mods, True)), Host(mouse(1, 1, 56, 60, mods))]


def keyboard_replace_cases():
    for flags in (0, 1, 2, 3, 4, 8, 16, 31):
        for code in (6, 20, 45, 51, 52, 53, 55, 68, 69, 70, 74, 80, 89, 108, 121, 133):
            event = Host(key(code, 5))
            yield "VT keyboard modes", f"replace-flags-{flags}-{code}", [
                b"\x1b[>3u", event, f"\x1b[={flags}u".encode(), event,
                b"\x1b[?u", Host(key(code, 5, action=0)), b"\x1b[<u", event]


def saved_color_cases():
    for fg in range(16):
        for bg in range(8):
            yield "Control strings", f"saved-color-{fg}-{bg}", [
                (8, 4), f"\x1b[38;5;{fg};{40 + bg}mX\x1b7".encode(),
                b"\x1b[0m\x1bP$qm\x1b\\", b"\x1b8\x1bP$qm\x1b\\", b"Y"]


def placement_height_cases():
    for row in range(1, 5):
        for height in (1, 2, 3, 5, 6, 7, 8, 9):
            for action in ("i", "I", "a", "A"):
                yield "Kitty graphics", f"delete-height-{row}-{height}-{action}", [
                    (8, 4, 8, 16), f"\x1b[{row};2H".encode(),
                    packet("a=T,i=7,p=1,C=1,s=2,v=2,c=1,r=2", b"RGBA" * 4),
                    (8, height, 8, 16), "image", packet(f"a=d,d={action},i=7"),
                    (8, 4, 8, 16), b"\x1b[6n"]


def redraw_cases():
    for width in range(4, 12):
        for bg in (0, 41, 47, 104):
            for label, text in (("empty", b"\r"), ("full", b"x" * width),
                                ("wide", "界".encode()), ("wrap", b"y" * (width + 1))):
                yield "Grid, cursor, editing, and SGR", f"redraw-{width}-{bg}-{label}", [
                    (width, 4), text, f"\x1b[{bg}m\r\x1b[2K".encode(), b"\x1b[6n",
                    b"\x1b[36mRun\x1b[0m\r\x1b[2Kok", b"\x1b[6n"]
    update = b"\r\x1b[2K\x1b[32mOK"
    for width in range(5, 13):
        for row in (1, 4):
            for cut in range(1, 9):
                yield "Session persistence", f"resume-redraw-{width}-{row}-{cut}", [
                    (width, 4), f"\x1b[{row};{width}H!\x1b[44m".encode(),
                    update[:cut], Host(b"V"), update[cut:], b"\x1b[6n"]


def height_cycle_cases():
    for width in (4, 8, 12, 16):
        for height in (1, 2, 3, 5, 7, 8, 15, 16):
            for lines in (0, 1, 8, 24):
                prefix = [(width, 6), b"row\r\n" * lines + b"X", (width, height)]
                suffix = [(width, 6), b"\x1b[6n", (width, 3), b"\r\x1b[2Klast"]
                name = f"height-cycle-{width}-{height}-{lines}"
                yield "Resize and history", name, prefix + suffix
                yield "Session persistence", f"resume-{name}", prefix + [Host(b"V")] + suffix


def prompt_redraw_cases():
    for marker in "ANLPBICD":
        for column in (1, 2, 4, 8):
            for row in range(1, 5):
                yield "OSC 8 and OSC 133", f"prompt-redraw-{marker}-{column}-{row}", [
                    (8, 4), f"\x1b[{row};{column}H\x1b]133;{marker}\x07x".encode(),
                    Host(bytes([76, column - 1, row - 1])), b"\r\x1b[2K$ ",
                    Host(bytes([76, 0, row - 1])), b"\x1b[6n"]


def alternate_key_cases():
    for code in (68, 69, 71, 72, 73, 74, 75, 78, 109, 112, 113, 114, 115, 116, 117, 119):
        for mods in range(8):
            event = Host(key(code, mods))
            yield "VT keyboard modes", f"alternate-key-{code}-{mods}", [
                (8, 4), event, b"\x1b[?1h\x1b[?1049h", event, b"\x1b[>9u", event,
                b"\x1b[?1049l", event, b"\x1b[?1l", event]


def palette_status_cases():
    for index in range(16):
        for attr, reset in ((1, 22), (2, 22), (3, 23), (5, 25), (7, 27), (8, 28), (9, 29), (53, 55)):
            yield "Control strings", f"palette-status-{index}-{attr}", [
                (8, 4), f"\x1b[{attr};38;5;{index};48;5;{15 - index}mX".encode(),
                b"\x1bP$qm\x1b\\", f"\x1b[{reset}mY".encode(), b"\x1bP$qm\x1b\\"]


def tab_screen_cases():
    for mode in (47, 1049):
        for width in range(8, 16):
            for column in range(1, 9):
                yield "Screen switching", f"tab-switch-{mode}-{width}-{column}", [
                    (width, 4), f"\x1b[3g\x1b[{column}G\x1bH\r\tX".encode(),
                    f"\x1b[?{mode}h\x1b[H\tA\x1b[6n".encode(),
                    f"\x1b[?{mode}l\r\tB\x1b[6n".encode()]


def edit_arity_cases():
    for op in ("@", "P", "X", "L", "M", "S", "T", "b"):
        for params in ("", "0", "1;", "1;2"):
            for column in (1, 2, 5, 8):
                yield "Grid, cursor, editing, and SGR", f"arity-{op}-{params}-{column}", [
                    (8, 4), b"12345678\r\n" * 3, f"\x1b[2;{column}HQ".encode(),
                    f"\x1b[{params}{op}".encode(), b"\x1b[6nZ"]


def movement_arity_cases():
    for op in "ABCDEFGHIJK`adef":
        for params in ("0", "2", "2;", "2;3"):
            for row in (2, 4):
                yield "Grid, cursor, editing, and SGR", f"motion-{op}-{params}-{row}", [
                    (8, 6), b"\x1b[2;5r", f"\x1b[{row};4H".encode(),
                    f"\x1b[{params}{op}".encode(), b"\x1b[6nX", b"\x1b[r"]


def editor_checkpoint_cases():
    for width in range(3, 11):
        for pos in range(1, 5):
            for cut in (1, 3, 4, 5):
                show = b"\x1b[?25h"
                yield "Session persistence", f"editor-restore-{width}-{pos}-{cut}", [
                    (width, 4), f"\x1b[{pos};{width}HX".encode(), b"\x1b[?25l",
                    show[:cut], Host(b"V"), show[cut:], b"\x1b[?25$p", b"Z\x1b[6n"]


def mouse_release_cases():
    for mode in (9, 1000, 1002, 1003):
        for wire in (1005, 1006, 1015, 1016):
            for button in range(1, 9):
                yield "Mouse wire format", f"release-edges-{mode}-{wire}-{button}", [
                    (8, 4, 8, 16), f"\x1b[?{mode};{wire}h".encode(),
                    Host(mouse(0, button, 63, 63, 7)), Host(mouse(2, button, 64, 64, 7, True)),
                    Host(mouse(1, button, 65, 65, 7)), Host(mouse(0, button, -1, 0))]


def alternate_height_cases():
    for mode in (47, 1049):
        for width in range(5, 13):
            for height in (1, 2, 3, 4, 7, 8, 15, 16):
                yield "Screen switching", f"retained-height-{mode}-{width}-{height}", [
                    (width, 5), b"row\r\n" * 24, f"\x1b[?{mode}h\x1b[Halt".encode(),
                    (width, height), f"\x1b[?{mode}l".encode(), (width, 4),
                    b"\x1b[6n", b"\x1b[?47h\x1b[6n", b"\x1b[?47l"]


def history_search_cases():
    for width in range(4, 12):
        for rows in (1, 3, 6, 10):
            for query in (b"ab", b"bc", b"de", b"ef"):
                yield "Search", f"history-search-{width}-{rows}-{query.decode()}", [
                    (width, 4), b"abcdef\r\n" * 8, Host(b"H" + query), (width, rows),
                    Host(b"S" + query), b"\x1b[3J", Host(b"H" + query)]


def keyboard_resume_cases():
    for flags in (0, 1, 2, 3, 4, 8, 16, 31):
        for code in (51, 52, 56, 57, 59, 60, 61, 62, 90, 95, 96, 97, 98, 104, 107, 108):
            yield "Session persistence", f"kitty-resume-{flags}-{code}", [
                (10, 3), f"\x1b[>{flags}u".encode(), Host(key(code, 3)), Host(b"V"),
                Host(key(code, 3, action=2)), Host(key(code, action=0)), b"\x1b[<u",
                Host(key(code))]


def link_overwrite_cases():
    for column in range(1, 9):
        for row in range(1, 5):
            for count in (1, 2, 3, 8):
                link = Host(bytes([76, column - 1, row - 1]))
                pos = f"\x1b[{row};{column}H".encode()
                yield "OSC 8 and OSC 133", f"link-erase-{column}-{row}-{count}", [
                    (8, 4), pos, b"\x1b]8;id=k;https://example.org\x1b\\xy\x1b]8;;\a", link,
                    pos + f"\x1b[{count}X".encode(), link, b"\x1b]133;A\a$ ", link]


def observe(engine, step):
    if isinstance(step, Host):
        return engine(step.request, host_input=True)[2]
    if step == "image":
        result = image(engine, 7)
        if not result:
            raise ValueError("Expected image 7")
        width, height, pixels, placements = result
        return json.dumps([width, height, pixels.hex(), placements]).encode()
    return engine(step)[2]


# These checkpoints deliberately preserve the live engine's wrap state.
# The reference clears it on restore, including on saved and hidden screens.
LIVE_WRAP_DIFFERENCES = {
    "restore-tab-wrap": (5, 6),
    "restore-saved-wrap-policy": (4,),
    "restore-retained-wrap-policy": (4,),
}


def replay(feature, name, steps, *, ghostty_wrap=False):
    digest = sha256()
    expected = () if ghostty_wrap else LIVE_WRAP_DIFFERENCES.get(name, ())
    # In legacy width mode an attached mark may leave the cached reference
    # row stale. Read the actual grid, including after replacing the terminal.
    grid = any(isinstance(step, bytes) and b"\x1b[?2027l" in step for step in steps)
    for chunk in CHUNKS:
        with session("ratty", 128, chunk=chunk) as a, session("ghostty", 128, chunk=chunk) as b:
            if feature == "Kitty graphics":
                image(a, 0)
            if feature == "Session persistence":
                b(b"J", host_input=True)
            if grid:
                b(b"Z", host_input=True)
            for i, step in enumerate(steps, 1):
                # Only Ratty receives the policy byte. The reference always
                # uses its normal restore operation on its own snapshot.
                request = Host(b"V\1") if ghostty_wrap and step == Host(b"V") else step
                left, right = observe(a, request), observe(b, step)
                if grid and step == Host(b"V"):
                    b(b"Z", host_input=True)
                if (left != right) != (i in expected):
                    raise ValueError(f"{name} changed at step {i}, chunk {chunk}")
                for result in (left, right):
                    digest.update(len(result).to_bytes(4, "little"))
                    digest.update(result)
    result = dict(name=name, steps=len(steps), matched=not expected, sha256=digest.hexdigest())
    if expected:
        result["different_steps"] = sorted(expected)
    return result


def check_matrix(features, matrix):
    rows = re.findall(r"^\| ([^|]+) \| (Matched|Partial|Host|Open) \| ([^|]+) \|", matrix, re.M)
    excluded = {name: "host" for name, status, _ in rows if status == "Host"} | SEPARATE
    names = {name for name, _, _ in rows}
    if names != set(features) | set(excluded) or len(features) + len(excluded) != len(rows):
        raise ValueError("Review missing, extra, or duplicate feature rows")
    for name, status, score in rows:
        expected = "Host" if status == "Host" else "Separate"
        if name in features:
            group = features[name]
            matches = sum(t["matched"] for t in group)
            if status == "Matched" and matches != len(group):
                raise ValueError(f"{name} has unmatched traces")
            expected = f"{matches}/{len(group)}"
        if score != expected:
            raise ValueError(f"{name} should report {expected} in COMPATIBILITY.md")
    traces = [trace for group in features.values() for trace in group]
    matched = sum(t["matched"] for t in traces)
    checks = sum(t["steps"] for t in traces) * len(CHUNKS)
    headline = f"**{matched} of {len(traces)} named traces match** across {len(features)} feature rows"
    if headline not in matrix or f"makes {checks:,} comparisons." not in matrix:
        raise ValueError("Review trace and comparison totals in COMPATIBILITY.md")
    return excluded


def report(traces, matrix):
    features = {}
    seen = set()
    sequences = set()
    restored = []
    for feature, name, steps in traces:
        if not steps or name in seen or tuple(steps) in sequences:
            raise ValueError(f"Empty or duplicate trace {name}")
        if Host(b"V\1") in steps or (Host(b"V") in steps) != (feature == "Session persistence"):
            raise ValueError(f"Use a policy-neutral restore in Session persistence for {name}")
        seen.add(name)
        sequences.add(tuple(steps))
        features.setdefault(feature, []).append(replay(feature, name, steps))
        if feature == "Session persistence":
            restored.append(replay(feature, name, steps, ghostty_wrap=True))
    excluded = check_matrix(features, matrix)
    # Non-restore traces have identical requests for both policies.
    shared = [t for f, group in features.items() if f != "Session persistence" for t in group]
    optional = dict(matched=sum(t["matched"] for t in shared + restored),
                    shared=len(shared), persistence=restored,
                    extra_comparisons=sum(t["steps"] for t in restored) * len(CHUNKS))
    summary = f"**{optional['matched']} of {len(seen)} with Ghostty restore**"
    if summary not in matrix:
        raise ValueError("Review the Ghostty restore total in COMPATIBILITY.md")
    return dict(reference="libghostty-vt 1.0.0", chunks=list(CHUNKS), excluded=excluded,
                feature_count=len(features), traces=len(seen),
                checkpoints=sum(t["steps"] for group in features.values() for t in group) * len(CHUNKS),
                matched=sum(t["matched"] for group in features.values() for t in group),
                features=features, ghostty_restore=optional)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--case", choices=[name for _, name, _ in cases()] + ["restore-tab-wrap-ghostty"])
    parser.add_argument("--ghostty-wrap", action="store_true", help="Use the Ghostty restore rule for --case")
    parser.add_argument("--json", type=Path, default=ROOT / "build/behavior.json")
    args = parser.parse_args()
    if args.ghostty_wrap and not args.case:
        parser.error("Use --ghostty-wrap with --case. The full report checks both policies.")
    if args.case:
        if args.case == "restore-tab-wrap-ghostty":
            args.case, args.ghostty_wrap = "restore-tab-wrap", True
        trace = next(t for t in cases() if t[1] == args.case)
        result = replay(*trace, ghostty_wrap=args.ghostty_wrap)
        print(json.dumps(result, indent=2))
        baseline = json.loads(BASELINE.read_text())
        group = baseline["features"][trace[0]]
        if args.ghostty_wrap and trace[0] == "Session persistence":
            group = baseline["ghostty_restore"]["persistence"]
        if result not in group:
            raise SystemExit("Behavior changed")
        return
    result = report(cases(), (ROOT / "COMPATIBILITY.md").read_text())
    if BASELINE.exists() and args.json.exists() and args.json.samefile(BASELINE):
        parser.error("Write the candidate report to a separate file")
    args.json.parent.mkdir(parents=True, exist_ok=True)
    args.json.write_text(json.dumps(result, indent=2) + "\n")
    print(f"{result['matched']}/{result['traces']} matching traces across {result['feature_count']} features")
    print(f"{result['ghostty_restore']['matched']}/{result['traces']} with Ghostty restore")
    if args.json.read_bytes() != BASELINE.read_bytes():
        raise SystemExit("Behavior changed. Review the generated report against bench/behavior.json.")


if __name__ == "__main__":
    main()
