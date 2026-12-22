"""Compare two native Ratty releases in the same run, without a Ghostty process."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
from statistics import median
from unittest.mock import patch

import latency
import resize_bench
from probes import ENGINES, ROOT


def trial(previous, current, swap):
    # The two existing harnesses use fixed slot names. Assign the binaries
    # explicitly, then label each series by release role before exporting it.
    slots = ("ghostty", "ratty") if swap else ("ratty", "ghostty")
    roles = dict(zip(slots, ("previous", "current"), strict=True))
    with patch.dict(ENGINES, dict(zip(slots, (previous, current), strict=True))):
        _, data, sizes = next(resize_bench.workloads())
        height = resize_bench.measure(data, sizes, 31)
        live = latency.measure(latency.KEYS, 6, live=True)
    for record, fields in [(height, ("ns", "median_us")), (live, ("summary_ns", "samples_ns"))]:
        for field in fields:
            record[field] = {role: record[field][slot] for slot, role in roles.items()}
    return dict(first=roles["ratty"], height=height, neovim=live)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("previous", type=Path)
    p.add_argument("--cpu", type=int, default=min(os.sched_getaffinity(0)))
    p.add_argument("--json", type=Path, default=ROOT / "build/version-pair.json")
    args = p.parse_args()
    os.sched_setaffinity(0, {args.cpu})
    current = ENGINES["ratty"]
    hashes = dict(previous=sha256(args.previous.read_bytes()).hexdigest(),
                  current=sha256(current.read_bytes()).hexdigest())
    if hashes["previous"] == hashes["current"]:
        p.error("Use two distinct probe builds")
    results = [trial(args.previous, current, i % 2) for i in range(4)]
    summary = {}
    for role in hashes:
        def p95(metric):
            return median(t["neovim"]["summary_ns"][role][metric]["p95"] for t in results) / 1000

        summary[role] = dict(height=median(t["height"]["median_us"][role] for t in results),
                             neovim_extract_p95=p95("extract"), neovim_total_p95=p95("total"))
    cpu = next(line.split(":", 1)[1].strip() for line in Path("/proc/cpuinfo").read_text().splitlines()
               if line.startswith("model name"))
    report = dict(cpu=cpu, logical_cpu=args.cpu, binaries=hashes, metrics=latency.METRICS,
                  summary_us=summary, trials=results)
    args.json.parent.mkdir(parents=True, exist_ok=True)
    args.json.write_text(json.dumps(report, indent=2) + "\n")
    print(summary)


if __name__ == "__main__":
    main()
