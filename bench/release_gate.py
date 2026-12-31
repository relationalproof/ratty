"""Compare paired portable builds on the same Linux CPU."""
import hashlib
import json
import os
from pathlib import Path
from statistics import median
import subprocess

CASES = ("scrollback", "hidden-primary", "primary", "alternate", "short", "redraw")
PAIRS = 12
BUDGETS = {"p50": 15, "p95": 25}
PROBES = {name: Path(f"build/release-{name}") for name in ("previous", "current")}


def decode(raw):
    header, _, snapshot = raw.partition(b"\n")
    samples = [int(value) for value in header.split()]
    if len(samples) != 31 or min(samples) <= 0 or not snapshot:
        raise ValueError("Invalid release probe output")
    return samples, hashlib.sha256(snapshot).hexdigest()


def assess(changes, budget):
    count = sum(value > budget for value in changes)
    return dict(change_pct=median(changes), over_budget=count,
                flagged=count * 4 > len(changes) * 3)


def evaluate(pairs):
    stats = {}
    # Nearest ranks in a sample of 31 batches.
    for metric, index in (("p50", 15), ("p95", 29)):
        changes = []
        for pair in pairs:
            old, new = (sorted(pair[key])[index] for key in PROBES)
            changes.append(100 * (new - old) / old)
        stats[metric] = assess(changes, BUDGETS[metric])
    return stats


def compare(case, run=subprocess.check_output, *, probes=PROBES):
    attempts = []
    digest = None
    for _ in range(2):
        pairs = []
        for i in range(PAIRS):
            pair = {}
            for key in (reversed(probes) if i % 2 else probes):
                samples, observed = decode(run([probes[key], case], timeout=30))
                if digest is not None and observed != digest:
                    raise ValueError(f"{case} snapshot mismatch for {key}")
                digest = observed
                pair[key] = samples
            pairs.append(pair)
        stats = evaluate(pairs)
        attempts.append(dict(pairs=pairs, stats=stats))
        failed = [key for key in BUDGETS if all(a["stats"][key]["flagged"] for a in attempts)]
        if not failed:
            break
    return dict(snapshot_sha256=digest, attempts=attempts, failed=failed)


def main():
    cpu = max(os.sched_getaffinity(0))
    os.sched_setaffinity(0, {cpu})
    hashes = {key: hashlib.sha256(path.read_bytes()).hexdigest() for key, path in PROBES.items()}
    if hashes["current"] == hashes["previous"]:
        raise ValueError("Expected different release binaries")
    results = {}
    for case in CASES:
        results[case] = compare(case)
        print(case, results[case]["attempts"][-1]["stats"], flush=True)
    report = dict(cpu=cpu, binaries=hashes, budgets_pct=BUDGETS, cases=results)
    Path("build/release-gate.json").write_text(json.dumps(report, indent=2) + "\n")
    failures = {name: r["failed"] for name, r in results.items() if r["failed"]}
    if failures:
        raise SystemExit(f"Confirmed release regressions {failures}")


if __name__ == "__main__":
    main()
