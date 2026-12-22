"""Compare actual host-to-PTY bytes after mode negotiation on both engines."""
import argparse
from collections import Counter
import json
from pathlib import Path
import struct

from probes import ROOT, session


def key(code, mods=0, text="", base=0, action=1, consumed=0, composing=False):
    """Use the public GhosttyKey numbering. Actions are release, press, repeat."""
    return struct.pack("<cBBBBBI", b"K", code, action, mods, consumed, composing, base) + text.encode()


def mouse(action, button, x, y, mods=0, held=False):
    """Use signed terminal pixels and the host's physical button state."""
    return struct.pack("<cBBBBii", b"M", action, button, mods, held, x, y)


def physical_keys():
    for code in range(176):
        for mods in [*range(16), 16, 32, 49]:
            yield key(code, mods)
        for action in (0, 2):
            yield key(code, 5, action=action)
        yield key(code, composing=True)


def layout_keys():
    for code, text, base in [(20, "a", "a"), (20, "A", "a"), (20, "ф", "ф"),
                             (20, "Ф", "ф"), (49, ":", ";"), (8, "@", "2"),
                             (63, " ", " "), (0, "文", "文"), (0, "e\u0301", ""),
                             (0, "👩🏾‍💻", ""), (20, "", "a"), (0, "", ""),
                             (20, "\x01", "a"), (53, "x", ""), (58, "入力", ""),
                             (120, "é", ""), (64, "\t", ""), (78, "↑", "")]:
        for mods in (0, 1, 2, 4, 6, 3, 5, 8, 16, 33, 63):
            for action in (0, 1, 2):
                for used in (0, mods):
                    yield key(code, mods, text, ord(base) if base else 0, action, used)
    for code, char in enumerate("abcdefghijklmnopqrstuvwxyz", 20):
        for mods in (2, 3, 6):
            yield key(code, mods, char, ord(char))
            yield key(code, mods, char.upper(), ord(char))
    for char in range(32, 128):
        yield key(0, 2, chr(char), char)


def pointer_events():
    for action in range(3):
        for button in range(12):
            for mods in (0, 1, 2, 4, 7, 15):
                yield mouse(action, button, 12 + 13 * mods, 47, mods, button != 0)
    for x, y in [(0, 0), (9, 20), (10, 21), (2220, 3), (2230, 3), (3200, 546),
                 (3201, 547), (-1, 1), (2, -5), (21, 22), (22, 23)]:
        for action in (0, 2, 2, 1):
            yield mouse(action, 1, x, y, 0, action != 1)


def sessions():
    for mode in [b"", b"\x1b[?1h", b"\x1b=", b"\x1b[?66h\x1b[?1035l",
                 b"\x1b[?67h", b"\x1b[?1036l", b"\x1b[>4;2m", b"\x1b[>4;2m\x1b[>4m"]:
        yield "legacy", mode, physical_keys()
        yield "layout", mode, layout_keys()
    for flags in range(32):
        mode = f"\x1b[>{flags}u".encode()
        if flags in (1, 2, 8, 31):
            yield "kitty_physical", mode, physical_keys()
        yield "kitty_layout", mode, layout_keys()
    for seq in [b"\x1b[>8u\x1b[=3;2u", b"\x1b[>31u\x1b[=8;3u", b"\x1b[>3u\x1b[>8u\x1b[<u",
                b"\x1b[>3u\x1b[?1049h", b"\x1b[>8u\x1b[?1049h\x1b[>1u\x1b[?1049l"]:
        yield "kitty_stack", seq, layout_keys()
    for mode in (47, 1047, 1049):
        enter, leave = (f"\x1b[?{mode}{suffix}".encode() for suffix in "hl")
        yield "kitty_stack", enter + b"\x1b[>8u" + leave + enter, layout_keys()
    for depth in (7, 8, 9, 16):
        yield "kitty_stack", b"\x1b[>1u" * depth + b"\x1b[<8u", physical_keys()
    for tracking in (None, 9, 1000, 1002, 1003):
        for fmt in (None, 1005, 1006, 1015, 1016):
            mode = b"".join(f"\x1b[?{n}h".encode() for n in (tracking, fmt) if n)
            yield "mouse", mode, pointer_events()
    for mode in (b"\x1b[?1000;1003h\x1b[?1000l", b"\x1b[?1002;1006;1016h\x1b[?1006l"):
        yield "mouse", mode, pointer_events()
    for mode in (b"", b"\x1b[?1004;2004h", b"\x1b[?1004;2004h\x1b[?1004;2004l",
                 b"\x1b[?1004;2004h\x1bc"):
        yield "paste", mode, [b"P" + data for data in [b"", b"line\r\nnext", bytes(range(128)),
                                                       "中文🙂".encode(), b"\x1b[201~"]]
        yield "focus", mode, [b"F\x01", b"F\x00"]


def compare():
    totals, failures = Counter(), Counter()
    for group, mode, events in sessions():
        with session("ratty") as ratty, session("ghostty") as ghostty:
            if group == "mouse":
                for send in (ratty, ghostty):
                    send((320, 26))
            if mode:
                if ratty(mode)[2] != ghostty(mode)[2]:
                    raise AssertionError(f"Setup differs for {mode!r}")
            for event in events:
                totals[group] += 1
                actual = ratty(event, host_input=True)[2]
                expected = ghostty(event, host_input=True)[2]
                if actual != expected:
                    failures[group] += 1
                    if failures[group] <= 12:
                        print(group, mode, event.hex(), actual, expected)
    print("Input comparisons", dict(totals), "differences", dict(failures))
    if failures:
        raise SystemExit(1)
    return dict(totals)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--json", type=Path)
    args = parser.parse_args()
    result = compare()
    if args.json:
        args.json.write_text(json.dumps(result, indent=2) + "\n")
    if result != json.loads((ROOT / "bench/input_counts.json").read_text()):
        raise SystemExit("Input coverage changed")
    print(sum(result.values()), "input events matched")
