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


def replay(feature, name, steps):
    digest = sha256()
    # The reference drops a delayed wrap away from the right edge on restore.
    # Keep both divergent observations in the digest and require the same
    # positions at every chunk size. test_migration checks the live controls.
    # REP reads the adjoining base in Ratty. The reference remembers the
    # last printed scalar even after an intervening cursor motion.
    expected = {"restore-tab-wrap": {5, 6}, "repeat-after-motion": {3}}.get(name, set())
    for chunk in CHUNKS:
        with session("ratty", 128, chunk=chunk) as a, session("ghostty", 128, chunk=chunk) as b:
            if feature == "Kitty graphics":
                image(a, 0)
            if feature == "Session persistence":
                b(b"J", host_input=True)
            for i, step in enumerate(steps, 1):
                left, right = observe(a, step), observe(b, step)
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
    for feature, name, steps in traces:
        if not steps or name in seen or tuple(steps) in sequences:
            raise ValueError(f"Empty or duplicate trace {name}")
        seen.add(name)
        sequences.add(tuple(steps))
        features.setdefault(feature, []).append(replay(feature, name, steps))
    excluded = check_matrix(features, matrix)
    return dict(reference="libghostty-vt 1.0.0", chunks=list(CHUNKS), excluded=excluded,
                feature_count=len(features), traces=len(seen),
                checkpoints=sum(t["steps"] for group in features.values() for t in group) * len(CHUNKS),
                matched=sum(t["matched"] for group in features.values() for t in group),
                features=features)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--case", choices=[name for _, name, _ in cases()])
    parser.add_argument("--json", type=Path, default=ROOT / "build/behavior.json")
    args = parser.parse_args()
    if args.case:
        trace = next(t for t in cases() if t[1] == args.case)
        result = replay(*trace)
        print(json.dumps(result, indent=2))
        if result not in json.loads(BASELINE.read_text())["features"][trace[0]]:
            raise SystemExit("Behavior changed")
        return
    result = report(cases(), (ROOT / "COMPATIBILITY.md").read_text())
    if BASELINE.exists() and args.json.exists() and args.json.samefile(BASELINE):
        parser.error("Write the candidate report to a separate file")
    args.json.parent.mkdir(parents=True, exist_ok=True)
    args.json.write_text(json.dumps(result, indent=2) + "\n")
    print(f"{result['matched']}/{result['traces']} matching traces across {result['feature_count']} features")
    if args.json.read_bytes() != BASELINE.read_bytes():
        raise SystemExit("Behavior changed. Review the generated report against bench/behavior.json.")


if __name__ == "__main__":
    main()
