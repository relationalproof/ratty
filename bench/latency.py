"""Compare persistent VT probes through a common offscreen renderer."""
import argparse
from contextlib import contextmanager
from functools import cache
from hashlib import sha256
import json
from math import ceil
import os
from pathlib import Path
import platform
import select
from statistics import median
import subprocess
import sys
from time import monotonic, perf_counter_ns

from nvim_capture import NVIM, editor, read_frame
from probes import COLS, ENGINES, ROOT, ROWS, decode, session
from raster import Canvas, FONT, H, W, Pango, cairo

KEYS = b"ratty\x7fy\rterminal\rvirtual screen\rline edit\x7fs"
METRICS = ("feed", "extract", "paint", "total", "decode")


def streams():
    yield "redraw", [
        f"\r\x1b[2K\x1b[36mBuilding\x1b[0m [{'#' * i:<32}] {i}/32".encode()
        for i in range(33)
    ]
    for name, text in [("log", "INFO processing task"), ("cjk", "\x1b[32m正在執行測試\x1b[0m")]:
        yield name, [
            "".join(f"{text} {i:04d}\r\n" for i in range(start, start + ROWS)).encode()
            for start in range(0, 33 * ROWS, ROWS)
        ]


def key_frame(master, key):
    """Neovim brackets insert-mode updates by hiding and showing the cursor."""
    os.write(master, bytes([key]))
    data = bytearray()
    deadline = monotonic() + 3
    while not data.endswith(b"\x1b[?25h"):
        remaining = deadline - monotonic()
        if remaining <= 0 or not select.select([master], [], [], remaining)[0]:
            raise TimeoutError("Neovim did not show the cursor after a key")
        part = os.read(master, 65536)
        if not part or len(data) + len(part) > 65536:
            raise ValueError("Incomplete or oversized Neovim update")
        data.extend(part)
    return bytes(data)


@contextmanager
def startup():
    with editor("set noshowmode noruler laststatus=0", "startinsert") as master:
        yield master, read_frame(master, ending=b"\x1b[?25h")


def check_variant(reference, candidate):
    """Replay both startup streams on both probes before admitting any samples."""
    print(f"Neovim startup input {sha256(reference).hexdigest()} -> "
          f"{sha256(candidate).hexdigest()}", file=sys.stderr, flush=True)
    outputs = set()
    for name in ENGINES:
        for data in (reference, candidate):
            with session(name) as exchange:
                raw = exchange(data)[2]
            canvas = Canvas()
            canvas.paint(decode(raw, grouped=True))
            outputs.add((raw, sha256(canvas.surface.get_data()).digest()))
    if len(outputs) != 1:
        raise ValueError("Neovim startup variant changed a terminal frame or pixels")


@cache
def reference_startup():
    """Use one repeatable startup across all engine orders and release pairs."""
    seen = []
    for _ in range(3):
        with startup() as (_, data):
            if data in seen:
                return data
            if seen:
                check_variant(seen[0], data)
            seen.append(data)
    raise ValueError("No repeated Neovim startup in three launches")


@contextmanager
def live_editor():
    reference = reference_startup()
    for _ in range(3):
        with startup() as live:
            if live[1] == reference:
                yield live
                return
            check_variant(reference, live[1])
    raise ValueError("No matching Neovim startup in three launches")


def trial(exchange, canvas, inputs, live=None, *, decoder=decode):
    samples = []
    row_cache = {}
    signatures = []
    master = None
    if live is not None:
        master, initial = live
        raw = exchange(initial)[2]
        canvas.paint(decoder(raw, row_cache=row_cache, grouped=True))
        signatures.append((sha256(initial).digest(), sha256(raw).digest(),
                           sha256(canvas.surface.get_data()).digest()))
    x = y = 0
    for index, item in enumerate(inputs):
        start = perf_counter_ns()
        data = item if master is None else key_frame(master, item)
        feed, extract, raw = exchange(data)
        before_decode = perf_counter_ns()
        view = decoder(raw, row_cache=row_cache, grouped=True)
        before_paint = perf_counter_ns()
        canvas.paint(view)
        end = perf_counter_ns()
        if master is not None:
            if item == 13:
                x, y = 0, y + 1
            elif item == 127:
                x -= 1
            else:
                x += 1
                # Neovim may advance over an untouched blank for a space.
                # The raw frame comparison still distinguishes those two cells.
                glyph = view["cell_rows"][y][x - 1][0]
                if (glyph or " ") != chr(item):
                    raise ValueError(f"Missing typed character at key {index}")
            if view["cursor"] != (x, y, 1):
                raise ValueError(f"Unexpected cursor after key {index}")
        # Check each update after stopping the clock, including the warmup.
        signatures.append((sha256(data).digest(), sha256(raw).digest(),
                           sha256(canvas.surface.get_data()).digest()))
        if index:
            samples.append([feed, extract, end - before_paint, end - start,
                            before_paint - before_decode])
    return samples, signatures


def measure(inputs, runs, live=False, *, decoders=None, renderers=None, roles=None):
    samples = {name: [] for name in ENGINES}
    expected = None
    order = list(ENGINES)
    for run in range(1, runs + 1):
        for name in order:
            decoder = decode if decoders is None else decoders[name]
            canvas = Canvas() if renderers is None else renderers[name]()
            with session(name) as exchange:
                if live:
                    with live_editor() as active:
                        times, captures = trial(exchange, canvas, inputs, active, decoder=decoder)
                else:
                    times, captures = trial(exchange, canvas, inputs, decoder=decoder)
            label = roles[name] if roles else name
            if expected is None:
                expected = captures
                baseline = label
            for i, (left, right) in enumerate(zip(expected, captures, strict=True)):
                if left != right:
                    stages = ("input", "frame", "pixels")
                    changes = [
                        f"{stage} {a.hex()} -> {b.hex()}"
                        for stage, a, b in zip(stages, left, right, strict=True) if a != b
                    ]
                    raise ValueError(
                        f"{baseline} vs {label} mismatch in run {run} at update {i} "
                        + ", ".join(changes)
                    )
            samples[name].extend(times)
        order.reverse()
    summary = {}
    for name, times in samples.items():
        summary[name] = {}
        for metric, values in zip(METRICS, zip(*times), strict=True):
            summary[name][metric] = {
                "p50": median(values), "p95": sorted(values)[ceil(len(values) * .95) - 1],
            }
    digests = [sha256(b"".join(parts)).hexdigest() for parts in zip(*expected)]
    return dict(summary_ns=summary, samples_ns=samples, input_sha256=digests[0],
                frames_sha256=digests[1], pixels_sha256=digests[2])


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--cpu", type=int, default=min(os.sched_getaffinity(0)))
    parser.add_argument("--runs", type=int, default=4)
    parser.add_argument("--json", type=Path, default=ROOT / "build/latency.json")
    args = parser.parse_args()
    if args.runs < 2 or args.runs % 2:
        parser.error("Use an even number of runs to balance engine order")
    os.sched_setaffinity(0, {args.cpu})
    report = dict(logical_cpu=args.cpu, runs=args.runs, dimensions=[COLS, ROWS],
                  python=platform.python_version(), cairo=cairo.cairo_version_string(),
                  pango=Pango.version_string(), cell_pixels=[W, H], metrics=METRICS,
                  font=subprocess.check_output(["fc-match", FONT], text=True).strip(),
                  nvim=subprocess.check_output([NVIM, "--version"], text=True).splitlines()[0],
                  binaries={k: sha256(v.read_bytes()).hexdigest() for k, v in ENGINES.items()},
                  workloads={})
    for name, inputs in [*streams(), ("neovim", KEYS)]:
        result = measure(inputs, args.runs, live=name == "neovim")
        report["workloads"][name] = result
        for engine, stats in result["summary_ns"].items():
            print(name, engine, "µs (p50/p95)", *[
                f"{metric} {s['p50']/1e3:.2f}/{s['p95']/1e3:.2f}" for metric, s in stats.items()
            ], flush=True)
    args.json.parent.mkdir(parents=True, exist_ok=True)
    args.json.write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
