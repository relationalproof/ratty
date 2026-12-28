"""Alternate two native Ratty builds on one CPU, checking identical outputs."""
import argparse
from hashlib import sha256
from math import ceil
import json
import os
from pathlib import Path
from statistics import median, quantiles
from unittest.mock import patch

import resize_bench

from graphics_bench import SCENES, scene
from measure import MIB, workloads
from probes import ENGINES, ROOT, run


def height_transitions(sizes, trials, field="height_ns"):
    """Summarize each step of a repeated resize cycle after warm-up."""
    result = []
    for index, size in enumerate(sizes):
        # Each trial is paired before aggregating. Pooling observations across
        # releases or directions would mix distinct sources of latency.
        timings = {role: [sorted(t[role][field][index::len(sizes)]) for t in trials]
                   for role in ("current", "previous")}
        step = dict(before=sizes[index - 1], after=size)
        for name, percentile in (("p50", median), ("p95", lambda values: values[ceil(0.95 * len(values)) - 1])):
            current = [percentile(v) for v in timings["current"]]
            previous = [percentile(v) for v in timings["previous"]]
            changes = [100 * (new / old - 1) for new, old in zip(current, previous, strict=True)]
            q1, mid, q3 = quantiles(changes, n=4, method="inclusive")
            step[name] = dict(current_ns=median(current), previous_ns=median(previous),
                              change_pct=mid, q1_pct=q1, q3_pct=q3)
        result.append(step)
    return result


def focused(versions, pairs):
    """Compare height changes and unchanged image layers on adjacent runs."""
    cycles = {name: (data, sizes) for name, data, sizes in resize_bench.workloads()
              if name in ("height", "blank")}
    data, sizes = cycles["height"]
    blank_data, blank_sizes = cycles["blank"]
    trials = []
    outputs = set()
    for i in range(pairs):
        first, second = ("current", "previous") if i % 2 else ("previous", "current")
        with patch.dict(ENGINES, ratty=versions[first], ghostty=versions[second]):
            # The resize driver checks every full frame across its two slots.
            result = resize_bench.measure(data, sizes, 31)
            blank = resize_bench.measure(blank_data, blank_sizes, 31)
        times = {}
        for role, slot in ((first, "ratty"), (second, "ghostty")):
            with patch.dict(ENGINES, ratty=versions[role]):
                image = scene("static", 61)
            outputs.add(image["sha256"])
            times[role] = dict(height_ns=result["ns"][slot], blank_ns=blank["ns"][slot],
                               static_ns=image["summary_ns"]["incremental"])
        if len(outputs) != 1:
            raise ValueError("Static image output changed")
        trials.append(dict(first=first, **times))

    def change(metric):
        ratios = [metric(t["current"]) / metric(t["previous"]) for t in trials]
        return 100 * (median(ratios) - 1)

    changes = dict(height=change(lambda t: median(t["height_ns"])),
                   blank=change(lambda t: median(t["blank_ns"])),
                   static_p50=change(lambda t: t["static_ns"]["p50"]),
                   static_p95=change(lambda t: t["static_ns"]["p95"]))
    return dict(change_pct=changes, trials=trials, static_sha256=outputs.pop(),
                height_transitions=height_transitions(sizes, trials),
                blank_transitions=height_transitions(blank_sizes, trials, "blank_ns"),
                blank_sha256=blank["sha256"], blank_sizes=blank_sizes,
                height_sha256=result["sha256"], sizes=sizes)


def redraw_workloads(size):
    """Include complete and interrupted redraws with several row representations."""
    patterns = {
        "plain": b"\r\x1b[2KProcessing files 37%",
        "indexed": b"\x1b[44m\r\x1b[2K\x1b[97mSearching...\x1b[0m",
        "rgb": b"\x1b[48;2;32;48;64m\r\x1b[2K\x1b[1mDownloading 50%\x1b[0m",
        "wide": "\r\x1b[2K執行中 75%".encode(),
    }
    for name, row in patterns.items():
        yield name, row * (size // len(row))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("previous", type=Path)
    parser.add_argument("--cpu", type=int, default=min(os.sched_getaffinity(0)))
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--focus", action="store_true",
                       help="Compare only height changes and static incremental painting")
    modes.add_argument("--redraw", action="store_true",
                       help="Compare progress line redraws across styles and write sizes")
    parser.add_argument("--pairs", type=int, default=10)
    parser.add_argument("--json", type=Path, default=ROOT / "build/paired.json")
    args = parser.parse_args()
    if args.pairs < 2 or args.pairs % 2:
        parser.error("Use a positive even number of pairs")
    os.sched_setaffinity(0, {args.cpu})
    versions = dict(previous=args.previous.resolve(), current=ENGINES["ratty"])
    report = dict(logical_cpu=args.cpu, pairs=args.pairs, ingestion={}, graphics={},
                  binaries={key: sha256(path.read_bytes()).hexdigest() for key, path in versions.items()})

    if (args.focus or args.redraw) and len(set(report["binaries"].values())) != 2:
        parser.error("Use two distinct probe builds")
    if args.focus:
        report["focus"] = focused(versions, args.pairs)
        print(report["focus"]["change_pct"])
        args.json.write_text(json.dumps(report, indent=2) + "\n")
        return

    def compare(target, name, measure):
        checks = set()
        metrics = {}
        for i in range(args.pairs):
            for label in list(versions)[::1 if i % 2 == 0 else -1]:
                with patch.dict(ENGINES, ratty=versions[label]):
                    checksum, timings = measure()
                checks.add(checksum)
                for key, value in timings.items():
                    metrics.setdefault(key, dict(previous=[], current=[]))[label].append(value)
        if len(checks) != 1:
            raise ValueError(f"Different outputs for {name}")
        for key, samples in metrics.items():
            # Keep each adjacent pair together to reduce drift between trials.
            ratio = median(new / old for old, new in zip(samples["previous"], samples["current"], strict=True))
            samples["change_pct"] = (ratio - 1) * 100
            print(name, key, f"{samples['change_pct']:+.1f}%")
        target[name] = dict(output_sha256=checks.pop(), timings=metrics)

    for name in (() if args.redraw else SCENES):
        def measure_image():
            result = scene(name, 31)
            checks = [result[k] for k in ("sha256", "damaged_pixels", "usage")]
            times = {f"{path}_{k}_ns": v for path, stats in result["summary_ns"].items()
                     for k, v in stats.items()}
            return sha256(json.dumps(checks, sort_keys=True).encode()).hexdigest(), times
        compare(report["graphics"], name, measure_image)

    inputs = redraw_workloads if args.redraw else workloads
    for history in (0, 1000):
        for chunk in (64, 16384):
            for name, data in inputs(4 * MIB):
                def measure_feed():
                    ns, frame = run("ratty", data, chunk, history)
                    return sha256(frame).hexdigest(), {"feed_ns": ns}
                compare(report["ingestion"], f"{history}-{chunk}-{name}", measure_feed)
    args.json.write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
