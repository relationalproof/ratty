"""Track relative ingestion speed against a release measured on paired probes."""
import argparse
import json
from math import isfinite
from pathlib import Path

from probes import ROOT

BASELINE = ROOT / "bench/results/v0.3.0"


def compare(before, after, tolerance):
    for field in ("chunk", "throughput_history"):
        if before[field] != after[field]:
            raise ValueError(f"Changed {field}")
    if not before["workloads"] or before["workloads"].keys() != after["workloads"].keys():
        raise ValueError("Changed workload set")
    rows = []
    for name, current in after["workloads"].items():
        previous = before["workloads"][name]
        if current["sha256"] != previous["sha256"]:
            raise ValueError(f"Changed input for {name}")

        def speed(result):
            rates = result["median_mib_s"]
            if any(not isfinite(rate) or rate <= 0 for rate in rates.values()):
                raise ValueError("Invalid measurement")
            return rates["ratty"] / rates["ghostty"]

        old, new = speed(previous), speed(current)
        change = (new / old - 1) * 100
        rows.append(dict(name=name, baseline_ratio=old, ratio=new, change_pct=change,
                         review=new < 1 or change < -tolerance))
    return rows


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("measurements", type=Path, nargs="+")
    parser.add_argument("--baseline", type=Path, default=BASELINE)
    parser.add_argument("--tolerance", type=float, default=15)
    parser.add_argument("--fail", action="store_true", help="fail on a review flag on a dedicated runner")
    parser.add_argument("--json", type=Path)
    args = parser.parse_args()
    if not 0 <= args.tolerance < 100:
        parser.error("Expected a tolerance from 0 to less than 100 percent")
    records = []
    print("### Ingestion speed relative to libghostty-vt\n")
    print("| History | Chunk | Workload | Baseline | Current | Change | Review |")
    print("| ---: | ---: | --- | ---: | ---: | ---: | --- |")
    for path in args.measurements:
        after = json.loads(path.read_text())
        history, chunk = after["throughput_history"], after["chunk"]
        baseline = args.baseline / f"throughput-{history}-{chunk}.json"
        before = json.loads(baseline.read_text())
        for row in compare(before, after, args.tolerance):
            records.append(dict(history=history, chunk=chunk, cpu=after["cpu"],
                                baseline_cpu=before["cpu"], **row))
            print(f"| {history} | {chunk} | {row['name']} | {row['baseline_ratio']:.2f}× | "
                  f"{row['ratio']:.2f}× | {row['change_pct']:+.1f}% | {'Yes' if row['review'] else ''} |")
    if args.json:
        args.json.write_text(json.dumps(records, indent=2) + "\n")
    if args.fail and any(r["review"] for r in records):
        raise SystemExit("Relative throughput requires review")


if __name__ == "__main__":
    main()
