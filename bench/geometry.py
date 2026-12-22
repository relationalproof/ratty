"""Compare every write and geometry change, including old history and replies."""
from dataclasses import dataclass
import random

from probes import COLS, ROWS, decode, differences, session


def cases():
    samples = {
        "short": "abc", "next": "abcd", "pending": "abcdefgh", "cross": "abcdefghijkl",
        "lines": "1\r\n2\r\n3\r\n4\r\n5\r\n6", "saved": "abcdef\x1b7g\x1b[H",
        "blank": "abc\x1b[2;6H", "spaces": "abc     ", "hard": "abcdef\r\nx",
        "wide": "1234567界語", "emoji": "a👩🏾‍💻b界", "style": "\x1b[1;32mabcde\x1b[0mfghij",
        "wrap-off": "abcdefghijk\x1b[?7l", "alternate": "\x1b[?1049habcdefghijk",
        "primary": "abcdef\x1b[?1049h\x1b[Hhi",
    }
    for name, text in samples.items():
        for w, h in [(4, 4), (5, 3), (12, 6), (8, 2)]:
            yield f"{name}-{w}x{h}", [(8, 4), text.encode(), (w, h), (10, 5),
                                      b"\x1b[?1049l\x1b[6n", b"\x1b8!\x1b[6n"]
    yield "sync", [(10, 4), b"\x1b[?2048h\x1b[?2026h", (6, 3),
                   b"\x1b[14t\x1b[16t\x1b[18t\x1b[?2026$p", (6, 3), (6, 3, 9, 18)]
    yield "margins", [(8, 4), b"\x1b[2;4r\x1b[?6h\x1b[3;2H", (10, 5), b"\x1bP$qr\x1b\\\x1b[6n"]
    yield "partial", [(8, 4), b"abc\xe7", (7, 3), b"\x95\x8c\x1b[3", (6, 4), b"1mX"]
    yield "one-column", [(8, 4), "a界b".encode(), (2, 4), (1, 4), (6, 4)]
    yield "scrolled-cursor", [(8, 4), b"ab\x1b7cdefghijklmno\x1b8", (4, 2), (9, 5), b"\x1b8"]
    yield "padding", [(8, 4), "\x1b[44m1234567界語".encode(), (4, 2), (9, 5)]
    for width in (6, 8, 12):
        yield f"no-wrap-grow-{width}", [(8, 4), b"1\r\n2\r\n3\r\n4\r\n5\r\n6\x1b[?7l\x1b[H",
                                       (width, 8), b"\x1b[6n"]
    rng = random.Random(1)
    for i in range(100):
        old = rng.randint(4, 18), rng.randint(2, 9)
        new = rng.randint(3, 20), rng.randint(2, 10)
        data = b"\r\n".join(bytes([65 + j]) * rng.randint(1, 25)
                            for j in range(rng.randint(1, 10)))
        yield f"round-trip-{i}", [old, data, new, old]


def unicode_cases():
    """Keep the same randomized inputs for both history policies."""
    rng = random.Random(7501)
    for i in range(300):
        old = rng.randint(4, 12), rng.randint(2, 7)
        new = rng.randint(2, 15), rng.randint(2, 9)
        chars = ["X", "界", "e\u0301", "🙂", " "]
        data = "\r\n".join("".join(rng.choices(chars, k=rng.randint(1, 12)))
                           for _ in range(rng.randint(1, 5)))
        yield str(i), [old, data.encode(), new, old]


def page_cases():
    """Cross one complete page with a one-line budget at each sampled width."""
    for cols in [*range(1, 257), 257, 320, 384, 512]:
        # A standard page holds fewer than 47,000 cells and row headers.
        # Include markers so equal history lengths alone cannot pass.
        yield str(cols), [(cols, 4), b"\n" * (47000 // (cols + 1)),
                          b"A\r\nB\r\nC\r\nD\r\nE\r\nF\r\nG\r\nH\r\n"]


def history_cases():
    """Resize while numbered scrollback is populated, then evict more pages."""
    lines = b"".join(f"{i:04}\r\n".encode() for i in range(1025))
    for start, end in [(40, 120), (64, 80), (80, 96), (96, 80), (96, 132),
                       (132, 80), (160, 255), (255, 120), (96, 1), (8, 255)]:
        for count in (999, 1025):
            yield f"{start}-{end}-{count}", [
                (start, 26), lines[:count * 6], (end, 20), b"\n" * 530,
                (start, 26), b"\n" * 1005,
            ]


@dataclass(frozen=True)
class HostInput:
    data: bytes


def compare_steps(steps, history=1000, chunks=(1, 7, 16384), *, bulk=False, restore=False, open_session=session):
    for chunk in chunks:
        cols, rows = COLS, ROWS
        with (open_session("ratty", history, chunk=chunk) as ratty,
              open_session("ghostty", history, chunk=chunk) as ghostty):
            for i, op in enumerate(steps):
                if isinstance(op, HostInput):
                    a = ratty(op.data, host_input=True)[2]
                    b = ghostty(op.data, host_input=True)[2]
                    if a != b:
                        return dict(step=i, chunk=chunk, differences={"input": [a.hex(), b.hex()]})
                    continue
                if isinstance(op, tuple):
                    cols, rows = op[:2]
                    parts = [op]
                elif bulk:
                    parts = [op]
                else:
                    parts = (op[j:j + chunk] for j in range(0, len(op), chunk))
                for part, block in enumerate(parts):
                    a, b = ratty(block)[2], ghostty(block)[2]
                    if restore:
                        # The trace has already been drained. Only the state
                        # following the trace is present in the restored dump.
                        resumed = ratty(b"V", host_input=True)[2]
                        if resumed != a[4 + int.from_bytes(a[:4], "little"):]:
                            return dict(step=i, chunk=chunk, part=part, differences={"restore": True})
                    if a != b:
                        return dict(step=i, chunk=chunk, part=part, differences=differences(
                            decode(a, cols=cols, rows=rows), decode(b, cols=cols, rows=rows), cols))
    return {}


def margin_cases():
    setup = b"\x1b[?69h\x1b[3;7s"
    streams = [
        b"1234567890", b"\x1b[3Gabcdefg", b"\x1b[?6h12345", b"\x1b[?6h\x1b[2;2H\x1b[6n",
        b"\x1b[?6h\x1b[99;99H", b"\x1b[3G\rX", b"\x1b[9G\rX", b"X\rY", b"\t!", b"\x1b[3G\t!",
        b"\x1b[3G\x1b[99C!", b"\x1b[99C!", b"\x1b[9G\x1b[99D!", b"\x1b[?6h\x1b[4;1H123456",
        b"\x1b[?6h\x1b[99GZ", b"\x1b[?6h\x1b[1GZ", b"\x1b[?6h\x1b[?69lX", b"\x1b[4G123456789012",
        b"\x1b[2;3r\x1b[?6habcdefghijk", b"\x1bP$qs\x1b\\", b"\x1b[9Gxyz",
        "\x1b[7G界".encode(), "\x1b[6G界".encode(), b"\x1b[7GX\x1b[?69lZ",
        b"\x1b[?6h\x1b[2;3H\x1b[?6n", b"\x1b[?6h\x1b[4;8s!", b"\x1b[7GX\x1b7\x1b[?69l\x1b8Y",
        b"\x1b[4;1H\n!", b"\x1b[?69l\x1bP$qs\x1b\\", b"\x1b[?6h\x1b[1;1H\x1b[9C!",
    ]
    for i, seq in enumerate(streams):
        yield f"margin-{i}", [(10, 4), setup, seq]
    fill = b"\r\n".join(bytes([c]) * 10 for c in b"abcd")
    for op in (b"L", b"M", b"2L", b"2M", b"S", b"T", b"@", b"P", b"X"):
        yield op.decode(), [(10, 4), fill, setup, b"\x1b[2;4H\x1b[" + op]
    for origin in (False, True):
        for col in (1, 3, 6, 7, 8, 10):
            move = (b"\x1b[?6h" if origin else b"") + f"\x1b[1;{col}H".encode()
            for i, action in enumerate((
                b"\x1b[2P", b"\x1b[2@", b"\x1b[5X", b"\x1b[1E", b"\x1b[1F",
                b"\x1b[9D", b"\x1b[Z", b"\x1b[9C", b"\x1bM", b"\x1bE", b"\t",
                b"\r", b"!@#$%", "❤️".encode(),
            )):
                yield f"edit-{origin}-{col}-{i}", [(10, 4), fill, setup, move + action]
    yield "resize", [(10, 4), setup, b"\x1b[?6hABC", (12, 6), b"\x1bP$qs\x1b\\"]


def column_cases():
    # Each frame ends at 80 columns. Reports sample the intermediate width.
    for i, data in enumerate((
        b"abc\x1b[?3h\x1b[?3$p",
        b"abc\x1b[?40;3l\x1b[?3$p",
        b"abc\x1b[?40;3h\x1b[?3$p\x1b[18t\x1b[?3l!",
        b"\x1b[?40;3h\x1b[1;132H\x1b[6n\x1b[?3l",
        b"\x1b[?40;3h\x1b[?3s\x1b[?3l\x1b[?3r\x1b[18t\x1b[?3l",
        b"\x1b[?5h\x1b[?5$p\x1b[?5l\x1b[?5$p",
    )):
        yield f"column-{i}", [(80, 4), data]


GROUPS = {
    "column_modes": (column_cases, 0, True),
    "horizontal_margins": (margin_cases, 0, False),
    "geometry": (cases, 1000, False),
    "unicode_resize": (unicode_cases, 1000, False),
    "unicode_resize_no_history": (unicode_cases, 0, False),
    "page_widths": (page_cases, 1, True),
    "history_resize": (history_cases, 1000, True),
}


def compare(group, steps):
    _, limit, bulk = GROUPS[group]
    return compare_steps(steps, history=limit, bulk=bulk,
                         restore=group in ("horizontal_margins", "column_modes"))


if __name__ == "__main__":
    bad = 0
    for group, (source, _, _) in GROUPS.items():
        for name, steps in source():
            diff = compare(group, steps)
            if diff:
                print(group, name, diff)
                bad += 1
    print("Missed", bad)
    raise SystemExit(bool(bad))
