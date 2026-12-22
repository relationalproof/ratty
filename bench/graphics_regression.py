"""Check graphics outputs on all machines and compare latency on matching CPUs."""
import argparse
import json
from math import isfinite
from pathlib import Path

from probes import ROOT

BASELINE = ROOT / "bench/results/v0.8.0/run-1/graphics-bench.json"


def select_baseline(after, path=BASELINE):
    before = json.loads(path.read_text())
    if path == BASELINE and before["cpu"] != after["cpu"]:
        alternate = json.loads((path.parent.parent / "xeon" / path.name).read_text())
        if alternate["cpu"] == after["cpu"]:
            return alternate
    return before


def compare(before, after, tolerance=20):
    if not 0 <= tolerance < 100:
        raise ValueError("Invalid tolerance")
    if any(before[k] != after[k] for k in ("runs", "size")) or not before["scenes"]:
        raise ValueError("Changed sample count or dimensions")
    if before["scenes"].keys() != after["scenes"].keys():
        raise ValueError("Changed graphics workloads")
    matched = before["cpu"] == after["cpu"]
    rows = []

    def record(name, old, new, same_model):
        if not all(isfinite(n) and n > 0 for n in (old, new)):
            raise ValueError("Expected positive measurements")
        delta = (new / old - 1) * 100 if same_model else None
        rows.append(dict(metric=name, current=new, baseline=old if same_model else None,
                         change_pct=delta, review=delta is not None and delta > tolerance))

    for name, scene in after["scenes"].items():
        previous = before["scenes"][name]
        for key in ("sha256", "damaged_pixels", "usage"):
            if previous[key] != scene[key]:
                raise ValueError(f"{name} changed {key}")
        for path in ("full", "incremental"):
            for percentile in ("p50", "p95"):
                record(f"{name}.{path}.{percentile}_ns",
                       previous["summary_ns"][path][percentile],
                       scene["summary_ns"][path][percentile], matched)
    record("private_kib", before["median_delta_kib"], after["median_delta_kib"], matched)
    return dict(cpu=after["cpu"], baseline_cpu=before["cpu"], cpu_match=matched,
                tolerance_pct=tolerance, comparisons=rows)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("measurement", type=Path)
    parser.add_argument("--baseline", type=Path, default=BASELINE)
    parser.add_argument("--tolerance", type=float, default=20)
    parser.add_argument("--fail", action="store_true")
    parser.add_argument("--json", type=Path, default=ROOT / "build/graphics-regression.json")
    args = parser.parse_args()
    after = json.loads(args.measurement.read_text())
    report = compare(select_baseline(after, args.baseline), after, args.tolerance)
    args.json.parent.mkdir(parents=True, exist_ok=True)
    args.json.write_text(json.dumps(report, indent=2) + "\n")
    print("### CPU image compositor and memory\n")
    print(f"Measured on {report['cpu']}. Baseline CPU is {report['baseline_cpu']}.\n")
    print("| Metric | Current | Change | Review |\n| --- | ---: | ---: | --- |")
    for row in report["comparisons"]:
        change = "n/a" if row["change_pct"] is None else f"{row['change_pct']:+.1f}%"
        print(f"| {row['metric']} | {row['current']} | {change} | {'Yes' if row['review'] else ''} |")
    if args.fail and any(row["review"] for row in report["comparisons"]):
        raise SystemExit(1)


if __name__ == "__main__":
    main()
