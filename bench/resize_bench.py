"""Measure in-process resize times while comparing complete persistent frames."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
from statistics import median

from probes import ENGINES, ROOT, session


def workloads():
    lines = b"".join(f"log {i:04d} ".encode() + b"abcdef" * 10 + b"\r\n" for i in range(600))
    widths = [(80, 26), (120, 26), (96, 26)]
    yield "height", lines, [(96, 16), (96, 40), (96, 26)]
    full = b"".join(f"{i:04d}\r\n".encode() for i in range(1025))
    yield "full", full, [(96, 16)]
    yield "blank", b"header", [(96, 16), (96, 40), (96, 26)]
    yield "lines", lines, widths
    yield "wrapped", b"0123456789abcdef" * 3000, widths
    yield "color", (b"\x1b[32m" + "界語".encode() * 16 + b"\x1b[0m\r\n") * 400, widths
    yield "clusters", ("👩🏾‍💻e\u0301界" * 6 + "\r\n").encode() * 300, widths
    yield "alternate", lines + b"\x1b[?1049h\x1b[H" + b"status\r\n" * 25, widths


def measure(data, sizes, runs, *, restart=False, history=1000, engines=ENGINES, frame_digest=None,
            restore_cursor=False):
    times = {name: [] for name in engines}
    first, second = engines
    with (session(first, history, executable=engines[first]) as a,
          session(second, history, executable=engines[second]) as b):
        order = [(first, a), (second, b)]
        for cycle in range(runs + 1):
            # Refill before each full-history shrink so every sample crosses
            # the eviction boundary. Exclude setup from the resize timings.
            if cycle and restart:
                a.restart(history, 65536)
                b.restart(history, 65536)
            if (not cycle or restart) and a(data)[2] != b(data)[2]:
                raise RuntimeError("Unequal initial frames")
            for size in sizes:
                frame = None
                for name, exchange in order:
                    ns, _, result = exchange(size)
                    if frame is not None and frame != result:
                        raise RuntimeError(f"Unequal frames at {size} in cycle {cycle}")
                    if cycle:
                        times[name].append(ns)
                    frame = result
                if frame_digest is not None:
                    frame_digest.update(len(frame).to_bytes(8, "little"))
                    frame_digest.update(frame)
                order.reverse()
        # The alternate frame hides primary reflow. Restore and compare it
        # outside the timed samples before discarding these terminals.
        if b"\x1b[?1049h" in data and a(b"\x1b[?1049l")[2] != b(b"\x1b[?1049l")[2]:
            raise RuntimeError("Unequal restored primary frames")
        if restore_cursor:
            # A saved cursor is invisible in the timed viewport frames.
            restore = b"\x1b8\x1b[6n"
            if a(restore)[2] != b(restore)[2]:
                raise RuntimeError("Unequal restored cursor frames")
    return dict(restart=restart, bytes=len(data), sha256=sha256(data).hexdigest(), sizes=sizes, ns=times,
                median_us={name: median(samples) / 1000 for name, samples in times.items()})


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--cpu", type=int, default=min(os.sched_getaffinity(0)))
    parser.add_argument("--runs", type=int, default=7)
    parser.add_argument("--json", type=Path, default=ROOT / "build/resize.json")
    args = parser.parse_args()
    if args.runs < 1:
        parser.error("Use a positive cycle count")
    os.sched_setaffinity(0, {args.cpu})
    cpu = next(line.split(":", 1)[1].strip() for line in Path("/proc/cpuinfo").read_text().splitlines()
               if line.startswith("model name"))
    results = {}
    for name, data, sizes in workloads():
        results[name] = measure(data, sizes, args.runs, restart=name == "full")
        print(name, results[name]["median_us"], flush=True)
    report = dict(cpu=cpu, logical_cpu=args.cpu, runs=args.runs, warmups=1, history=1000,
                  binaries={k: sha256(v.read_bytes()).hexdigest() for k, v in ENGINES.items()},
                  workloads=results)
    args.json.parent.mkdir(parents=True, exist_ok=True)
    args.json.write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
