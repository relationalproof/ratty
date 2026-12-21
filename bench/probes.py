"""Read and compare the common probe protocol. No subprocess time is measured."""
from pathlib import Path
import struct
import subprocess

ROOT = Path(__file__).resolve().parents[1]
ENGINES = {
    "ratty": ROOT / "bazel-bin/bench/ratty_probe",
    "ghostty": ROOT / "bench/ghost/target/release/ghost_probe",
}
COLS, ROWS = 96, 26
CELL = struct.Struct("<BIIIHBI")
META = struct.Struct("<BBBBBI")


def run(name, data, chunk=16384, history=1000):
    raw = subprocess.check_output(
        [ENGINES[name], str(chunk), "1", str(len(data)), str(history)],
        input=data, timeout=60,
    )
    elapsed, frame = raw.split(b"\n", 1)
    return int(elapsed), frame


def decode(frame):
    try:
        return _decode(frame)
    except (struct.error, IndexError) as exc:
        raise ValueError("Truncated frame") from exc


def _decode(frame):
    size, = struct.unpack_from("<I", frame)
    pos = size + 4
    trace = frame[4:pos]
    x, y, visible, pending, alternate, history = META.unpack_from(frame, pos)
    pos += META.size
    if x >= COLS or y >= ROWS or max(visible, pending, alternate) > 1:
        raise ValueError("Invalid cursor or screen")
    cells = []
    wraps = []
    for _ in range(ROWS + history):
        wraps.append(frame[pos])
        pos += 1
        for _ in range(COLS):
            width, fg, bg, ul, flags, underline, length = CELL.unpack_from(frame, pos)
            pos += CELL.size
            text = frame[pos:pos + length].decode()
            cells.append((text, width, fg, bg, ul, flags, underline))
            pos += length
    if pos != len(frame):
        raise ValueError("Invalid frame length")
    return dict(history_cells=cells[COLS * ROWS:], history_wraps=wraps[ROWS:],
                cursor=(x, y, visible), pending=pending, alternate=alternate,
                history=history, events=trace, wraps=wraps[:ROWS], cells=cells[:COLS * ROWS])


def differences(actual, reference):
    fields = ["text", "width", "foreground", "background", "underline_color",
              "flags", "underline"]
    result = {}
    for key in ("cursor", "pending", "alternate", "history", "events", "wraps", "history_wraps", "history_cells"):
        if actual[key] != reference[key]:
            result[key] = True
    for i, (a, b) in enumerate(zip(actual["cells"], reference["cells"], strict=True)):
        if a != b:
            for field, v, expected in zip(fields, a, b, strict=True):
                if v != expected:
                    detail = result.setdefault(field, {"count": 0, "first_xy": [i % COLS, i // COLS]})
                    detail["count"] += 1
    return result
