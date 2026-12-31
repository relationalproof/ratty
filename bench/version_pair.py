"""Compare two native Ratty releases in the same run, without a Ghostty process."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
from runpy import run_path
from statistics import median
from unittest.mock import patch

import latency
import resize_bench
from probes import ENGINES, ROOT, decode


def trial(previous, current, swap, previous_decoder=decode, previous_renderer=latency.Canvas):
    # The two existing harnesses use fixed slot names. Assign the binaries
    # explicitly, then label each series by release role before exporting it.
    slots = ("ghostty", "ratty") if swap else ("ratty", "ghostty")
    roles = dict(zip(slots, ("previous", "current"), strict=True))
    with patch.dict(ENGINES, dict(zip(slots, (previous, current), strict=True))):
        _, data, sizes = next(resize_bench.workloads())
        height = resize_bench.measure(data, sizes, 31)
        live = latency.measure(latency.KEYS, 6, live=True, roles=roles,
                               decoders={slots[0]: previous_decoder, slots[1]: decode},
                               renderers={slots[0]: previous_renderer, slots[1]: latency.Canvas})
    for record, fields in [(height, ("ns", "median_us")), (live, ("summary_ns", "samples_ns"))]:
        for field in fields:
            record[field] = {role: record[field][slot] for slot, role in roles.items()}
    return dict(first=roles["ratty"], height=height, neovim=live)


def summarize(results):
    """Pair within each trial before aggregating ratios across trials."""
    signatures = {(t["height"]["sha256"], t["neovim"]["input_sha256"],
                   t["neovim"]["frames_sha256"], t["neovim"]["pixels_sha256"])
                  for t in results}
    if len(signatures) != 1:
        raise ValueError("Output changed between trials")
    times = {}
    for role in ("previous", "current"):
        times[role] = {"height": [t["height"]["median_us"][role] for t in results]}
        for metric in latency.METRICS:
            times[role][f"neovim_{metric}_p95"] = [
                t["neovim"]["summary_ns"][role][metric]["p95"] / 1000 for t in results]
    summary = {role: {name: median(values) for name, values in metrics.items()}
               for role, metrics in times.items()}
    changes = {}
    for name, previous in times["previous"].items():
        if min(previous) <= 0:
            raise ValueError(f"Invalid baseline for {name}")
        ratios = [new / old for new, old in zip(times["current"][name], previous, strict=True)]
        changes[name] = 100 * (median(ratios) - 1)
    return summary, changes


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("previous", type=Path)
    p.add_argument("--previous-decoder", type=Path,
                   help="Execute a trusted earlier probes.py for the previous release only")
    p.add_argument("--previous-renderer", type=Path,
                   help="Execute a trusted earlier raster.py for the previous release only")
    p.add_argument("--pairs", type=int, default=4, help="Even number of alternating trials")
    p.add_argument("--cpu", type=int, default=min(os.sched_getaffinity(0)))
    p.add_argument("--json", type=Path, default=ROOT / "build/version-pair.json")
    args = p.parse_args()
    if args.pairs < 2 or args.pairs % 2:
        p.error("--pairs must be positive and even")
    os.sched_setaffinity(0, {args.cpu})
    current = ENGINES["ratty"]
    hashes = dict(previous=sha256(args.previous.read_bytes()).hexdigest(),
                  current=sha256(current.read_bytes()).hexdigest())
    if hashes["previous"] == hashes["current"]:
        p.error("Use two distinct probe builds")
    source = ROOT / "bench/probes.py"
    previous_decoder = run_path(str(args.previous_decoder))["decode"] if args.previous_decoder else decode
    decoder_hashes = dict(previous=sha256((args.previous_decoder or source).read_bytes()).hexdigest(),
                          current=sha256(source.read_bytes()).hexdigest())
    renderer = ROOT / "bench/raster.py"
    previous_renderer = run_path(str(args.previous_renderer))["Canvas"] if args.previous_renderer else latency.Canvas
    renderer_hashes = dict(previous=sha256((args.previous_renderer or renderer).read_bytes()).hexdigest(),
                           current=sha256(renderer.read_bytes()).hexdigest())
    results = [trial(args.previous, current, i % 2, previous_decoder, previous_renderer)
               for i in range(args.pairs)]
    summary, changes = summarize(results)
    cpu = next(line.split(":", 1)[1].strip() for line in Path("/proc/cpuinfo").read_text().splitlines()
               if line.startswith("model name"))
    report = dict(cpu=cpu, logical_cpu=args.cpu, binaries=hashes, decoders=decoder_hashes, renderers=renderer_hashes,
                  metrics=latency.METRICS,
                  pairs=args.pairs, summary_us=summary, change_pct=changes, trials=results)
    args.json.parent.mkdir(parents=True, exist_ok=True)
    args.json.write_text(json.dumps(report, indent=2) + "\n")
    print(summary)
    print("Paired time change (%)", changes)


if __name__ == "__main__":
    main()
