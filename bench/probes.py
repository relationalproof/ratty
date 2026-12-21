"""Read and compare the common probe protocol. No subprocess time is measured."""
from contextlib import contextmanager
import os
from pathlib import Path
import select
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


def read_exact(pipe, n):
    data = bytearray()
    while len(data) < n:
        if not select.select([pipe], [], [], 5)[0]:
            raise TimeoutError("Probe did not complete a frame")
        block = os.read(pipe.fileno(), n - len(data))
        if not block:
            raise EOFError("Incomplete probe response")
        data.extend(block)
    return bytes(data)


@contextmanager
def session(name):
    """Yield a function that returns feed ns, extraction ns, and one raw frame."""
    header = struct.Struct("<QQI")
    with subprocess.Popen([ENGINES[name], "--frames"], stdin=-1, stdout=-1) as proc:
        def exchange(data):
            if not 1 <= len(data) <= 65536:
                raise ValueError("A frame needs 1 to 65536 bytes")
            proc.stdin.write(struct.pack("<I", len(data)) + data)
            proc.stdin.flush()
            feed, extract, n = header.unpack(read_exact(proc.stdout, header.size))
            if n > 32 << 20:
                raise ValueError("Excessive probe response")
            return feed, extract, read_exact(proc.stdout, n)

        try:
            yield exchange
            proc.stdin.write(bytes(4))
            proc.stdin.flush()
            if proc.wait(timeout=5):
                raise RuntimeError(f"{name} frame probe failed")
        finally:
            if proc.poll() is None:
                proc.kill()


def decode(frame, *, row_cache=None):
    try:
        return _decode(frame, row_cache)
    except (struct.error, IndexError) as exc:
        raise ValueError("Truncated frame") from exc


def _decode(frame, row_cache):
    size, = struct.unpack_from("<I", frame)
    pos = size + 4
    trace = frame[4:pos]
    x, y, visible, pending, alternate, history = META.unpack_from(frame, pos)
    pos += META.size
    if x >= COLS or y >= ROWS or max(visible, pending, alternate) > 1:
        raise ValueError("Invalid cursor or screen")
    cells = []
    wraps = []
    for row in range(ROWS + history):
        wraps.append(frame[pos])
        pos += 1
        # Cached entries contain one complete row of self-delimiting cells.
        # Compare the exact bytes even when a change above moved this row.
        start = pos
        if row_cache is not None and row < ROWS and row in row_cache:
            previous, values = row_cache[row]
            if frame.startswith(previous, pos):
                cells.extend(values)
                pos += len(previous)
                continue
        for _ in range(COLS):
            width, fg, bg, ul, flags, underline, length = CELL.unpack_from(frame, pos)
            pos += CELL.size
            text = frame[pos:pos + length].decode()
            cells.append((text, width, fg, bg, ul, flags, underline))
            pos += length
        if row_cache is not None and row < ROWS and pos <= len(frame):
            row_cache[row] = frame[start:pos], tuple(cells[-COLS:])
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
