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
    "ghostty": ROOT / "build/public/ghost_probe",
}
COLS, ROWS = 96, 26
CELL = struct.Struct("<BIIIHBI")
META = struct.Struct("<HHBBBI")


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
        if len(block) == n:
            return block
        data.extend(block)
    return bytes(data)


def validate_geometry(dims, history=0):
    if (len(dims) not in (2, 4) or any(type(x) is not int or not 1 <= x <= 65535 for x in dims)
            or dims[0] * (dims[1] + history) > 1_000_000):
        raise ValueError("Invalid geometry or excessive frame size")


@contextmanager
def session(name, history=0, *, chunk=65536, executable=None):
    """Yield a function that returns feed ns, extraction ns, and one raw frame."""
    header = struct.Struct("<QQI")
    if not 0 <= history <= 1000:
        raise ValueError("Invalid history limit")
    if not 1 <= chunk <= 65536:
        raise ValueError("Invalid probe chunk size")
    command = [executable or ENGINES[name], "--frames", str(history), str(chunk)]
    with subprocess.Popen(command, stdin=-1, stdout=-1) as proc:
        def exchange(data, *, host_input=False):
            if host_input:
                if not isinstance(data, bytes) or not 1 <= len(data) <= 4096:
                    raise ValueError("Invalid host input")
                proc.stdin.write(struct.pack("<I", 0x80000000 | len(data)) + data)
            elif isinstance(data, tuple):
                if len(data) == 2:
                    data = (*data, 10, 21)
                validate_geometry(data, history)
                proc.stdin.write(struct.pack("<I4H", 0xffffffff, *data))
            elif not 1 <= len(data) <= 65536:
                raise ValueError("A frame needs 1 to 65536 bytes")
            else:
                proc.stdin.write(struct.pack("<I", len(data)) + data)
            proc.stdin.flush()
            feed, extract, n = header.unpack(read_exact(proc.stdout, header.size))
            if n > 32 << 20:
                raise ValueError("Excessive probe response")
            return feed, extract, read_exact(proc.stdout, n)

        def restart(history, chunk):
            if not 0 <= history <= 1000 or not 1 <= chunk <= 65536:
                raise ValueError("Invalid restart limits")
            proc.stdin.write(struct.pack("<III", 0xfffffffe, history, chunk))
            proc.stdin.flush()

        exchange.restart = restart
        exchange.pid = proc.pid
        try:
            yield exchange
            proc.stdin.write(bytes(4))
            proc.stdin.flush()
            if proc.wait(timeout=5):
                raise RuntimeError(f"{name} frame probe failed")
        finally:
            if proc.poll() is None:
                proc.kill()


def decode(frame, *, row_cache=None, cols=COLS, rows=ROWS, grouped=False):
    """Use grouped=True to reuse immutable viewport rows in the renderer."""
    try:
        return _decode(frame, row_cache, cols, rows, grouped)
    except (struct.error, IndexError) as exc:
        raise ValueError("Truncated frame") from exc


def _cells(frame, pos, count, target):
    for _ in range(count):
        width, fg, bg, ul, flags, underline, length = CELL.unpack_from(frame, pos)
        pos += CELL.size
        end = pos + length
        if end > len(frame):
            raise ValueError("Truncated cell text")
        text = frame[pos:end].decode()
        target.append((text, width, fg, bg, ul, flags, underline))
        pos = end
    return pos


def _cached_row(frame, pos, cols, cache, row):
    # Cell headers include the text length. Match at the current offset so
    # edits that grow or shrink an earlier glyph cannot shift a cache hit.
    previous = cache.get(row)
    if previous is not None and len(previous[1]) == cols:
        raw, values, blocks = previous
        if frame.startswith(raw, pos):
            return pos + len(raw), values
    else:
        blocks = ()
    start = pos
    cells = []
    updated = []
    changed = False
    for index, first in enumerate(range(0, cols, 6)):
        count = min(6, cols - first)
        if blocks and frame.startswith(blocks[index], pos):
            block = blocks[index]
            cells.extend(values[first:first + count])
            pos += len(block)
        else:
            offset = pos
            pos = _cells(frame, pos, count, cells)
            block = frame[offset:pos]
            if blocks and first + count < cols and not changed:
                # A single edited block may change the byte offset of every
                # cell that follows. Verify the encoded suffix at its new
                # position before reusing the remaining cells together.
                changed = True
                tail = blocks[index + 1:]
                suffix = b"".join(tail)
                if frame.startswith(suffix, pos):
                    pos += len(suffix)
                    cells.extend(values[first + count:])
                    updated.append(block)
                    updated.extend(tail)
                    break
        updated.append(block)
    values = tuple(cells)
    cache[row] = frame[start:pos], values, tuple(updated)
    return pos, values


def _cached_viewport(frame, pos, cols, rows, cache, wraps, cell_rows):
    # Group keys are negative so individual rows can still be reused after
    # an edit. Include wrap bytes and compare at the new byte offset.
    for start in range(0, rows, 4):
        stop = min(start + 4, rows)
        key = -1 - start
        previous = cache.get(key)
        if previous is not None:
            raw, flags, values = previous
            if len(values) == stop - start and len(values[0]) == cols and frame.startswith(raw, pos):
                pos += len(raw)
                wraps.extend(flags)
                cell_rows.extend(values)
                continue
        offset = pos
        for row in range(start, stop):
            wraps.append(frame[pos])
            pos, values = _cached_row(frame, pos + 1, cols, cache, row)
            cell_rows.append(values)
        cache[key] = frame[offset:pos], tuple(wraps[start:stop]), tuple(cell_rows[start:stop])
    return pos


def _decode(frame, row_cache, cols, rows, grouped):
    size, = struct.unpack_from("<I", frame)
    pos = size + 4
    trace = frame[4:pos]
    x, y, visible, pending, alternate, history = META.unpack_from(frame, pos)
    pos += META.size
    if x >= cols or y >= rows or max(visible, pending, alternate) > 1:
        raise ValueError("Invalid cursor or screen")
    cells = []
    cell_rows = []
    wraps = []
    first = 0
    if grouped and row_cache is not None:
        pos = _cached_viewport(frame, pos, cols, rows, row_cache, wraps, cell_rows)
        first = rows
    for row in range(first, rows + history):
        wraps.append(frame[pos])
        pos += 1
        if row < rows and row_cache is not None:
            pos, values = _cached_row(frame, pos, cols, row_cache, row)
            cells.extend(values)
        elif row < rows and grouped:
            target = []
            pos = _cells(frame, pos, cols, target)
            cell_rows.append(tuple(target))
        else:
            pos = _cells(frame, pos, cols, cells)
    if pos != len(frame):
        raise ValueError("Invalid frame length")
    viewport = dict(cell_rows=cell_rows) if grouped else dict(cells=cells[:cols * rows])
    return dict(history_cells=cells if grouped else cells[cols * rows:], history_wraps=wraps[rows:],
                cursor=(x, y, visible), pending=pending, alternate=alternate,
                history=history, events=trace, wraps=wraps[:rows], **viewport)


def differences(actual, reference, cols=COLS):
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
                    detail = result.setdefault(field, {"count": 0, "first_xy": [i % cols, i // cols]})
                    detail["count"] += 1
    return result


def events(trace):
    """Parse ordered events with length-prefixed fields."""
    fields = {b"H": 0, b"R": 0, b"D": 1, b"G": 1, b"B": 0,
              b"P": 1, b"W": 2, b"T": 1, b"C": 1, b"S": 6}
    pos = 0
    while pos < len(trace):
        tag = trace[pos:pos + 1]
        pos += 1
        if tag not in fields:
            raise ValueError("Unknown event")
        values = []
        for i in range(fields[tag]):
            if tag == b"S" and i == 2:
                values.append(trace[pos:pos + 1])  # Progress separates kind and ID.
                pos += 1
            if pos + 4 > len(trace):
                raise ValueError("Missing event length")
            size = int.from_bytes(trace[pos:pos + 4], "little")
            pos += 4
            if pos + size > len(trace):
                raise ValueError("Truncated event")
            values.append(trace[pos:pos + size])
            pos += size
        yield tag, values


def replies(trace):
    """Validate a complete event trace before returning ordered PTY writes."""
    return [values[0] for tag, values in events(trace) if tag == b"P"]
