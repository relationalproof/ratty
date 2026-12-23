"""Alternate two native Ratty builds on one CPU, checking identical outputs."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
from statistics import median

from graphics_bench import SCENES, scene
from measure import MIB, workloads
from probes import ENGINES, ROOT, run


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("previous", type=Path)
    parser.add_argument("--cpu", type=int, default=min(os.sched_getaffinity(0)))
    parser.add_argument("--pairs", type=int, default=10)
    parser.add_argument("--json", type=Path, default=ROOT / "build/paired.json")
    args = parser.parse_args()
    if args.pairs < 2 or args.pairs % 2:
        parser.error("Use a positive even number of pairs")
    os.sched_setaffinity(0, {args.cpu})
    versions = dict(previous=args.previous.resolve(), current=ENGINES["ratty"])
    report = dict(logical_cpu=args.cpu, pairs=args.pairs, ingestion={}, graphics={},
                  binaries={key: sha256(path.read_bytes()).hexdigest() for key, path in versions.items()})

    def compare(target, name, measure):
        checks = set()
        metrics = {}
        for i in range(args.pairs):
            for label in list(versions)[::1 if i % 2 == 0 else -1]:
                ENGINES["ratty"] = versions[label]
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

    for name in SCENES:
        def measure_image():
            result = scene(name, 31)
            checks = [result[k] for k in ("sha256", "damaged_pixels", "usage")]
            times = {f"{path}_{k}_ns": v for path, stats in result["summary_ns"].items()
                     for k, v in stats.items()}
            return sha256(json.dumps(checks, sort_keys=True).encode()).hexdigest(), times
        compare(report["graphics"], name, measure_image)

    for history in (0, 1000):
        for chunk in (64, 16384):
            for name, data in workloads(4 * MIB):
                def measure_feed():
                    ns, frame = run("ratty", data, chunk, history)
                    return sha256(frame).hexdigest(), {"feed_ns": ns}
                compare(report["ingestion"], f"{history}-{chunk}-{name}", measure_feed)
    args.json.write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
