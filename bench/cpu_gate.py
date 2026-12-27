"""Track short writes and height changes on multiple Linux logical CPUs."""
import argparse
from hashlib import sha256
import json
from math import ceil
import os
from pathlib import Path
from statistics import median

from measure import MIB, workloads
from native_gate import BUDGETS, adjacent, compare
from probes import ENGINES, run
import resize_bench


def select_cpus(allowed, requested=None):
    available = sorted(allowed)
    if requested is not None:
        if not requested or len(set(requested)) != len(requested) or not set(requested) <= set(allowed):
            raise ValueError("Choose distinct CPUs within the current affinity mask")
        return requested
    if len(available) <= 3:
        return available
    return [available[0], available[len(available) // 2], available[-1]]


def height_metrics(times, sizes):
    if len(times) != 31 * len(sizes) or not sizes or min(times) <= 0:
        raise ValueError("Expected 31 complete height cycles")
    def p95(values):
        return sorted(values)[ceil(len(values) * .95) - 1]
    metrics = dict(height_p50=median(times), height_p95=p95(times))
    for i, (_, height) in enumerate(sizes):
        metrics[f"to_{height}_p95"] = p95(times[i::len(sizes)])
    return metrics


def height_trial(paths, data, sizes, swap):
    engines = dict(reversed(list(paths.items()))) if swap else paths
    digest = sha256()
    result = resize_bench.measure(data, sizes, 31, engines=engines, frame_digest=digest)
    return digest.hexdigest(), {role: height_metrics(times, sizes)
                                for role, times in result["ns"].items()}


def measure_cpu(paths):
    cases = {}
    data = dict(workloads(4 * MIB))["short"]
    for history in (0, 1000):
        for chunk in (64, 16384):
            def feed():
                elapsed, frame = run("ratty", data, chunk, history)
                return sha256(frame).hexdigest(), dict(feed=elapsed)
            name = f"short-{history}-{chunk}"
            cases[name] = compare(name, lambda swap: adjacent(paths, swap, feed))
    _, lines, sizes = next(resize_bench.workloads())
    for name, stream in [("populated", lines), ("scrollback", b"example\r\n" * 600)]:
        cases[name] = compare(name, lambda swap: height_trial(paths, stream, sizes, swap))
    return cases


def summarize(samples):
    """Keep isolated regressions visible and fail on a majority for the same metric."""
    if not samples or not all(samples.values()):
        raise ValueError("Missing CPU samples")
    first = next(iter(samples.values()))
    summary = {}
    for cpu, cases in samples.items():
        if cases.keys() != first.keys():
            raise ValueError("Inconsistent CPU workloads")
        for name, case in cases.items():
            if case["signature"] != first[name]["signature"]:
                raise ValueError(f"{name} output changed on CPU {cpu}")
            stats = case["attempts"][-1]["stats"]
            if stats.keys() != first[name]["attempts"][0]["stats"].keys():
                raise ValueError("Inconsistent CPU metrics")
            for key, stat in stats.items():
                row = summary.setdefault(f"{name}/{key}", dict(changes_pct={}, confirmed=[]))
                row["changes_pct"][cpu] = stat["change_pct"]
                if key in case["failed"]:
                    row["confirmed"].append(cpu)
    for row in summary.values():
        row["median_pct"] = median(row["changes_pct"].values())
        row["failed"] = len(row["confirmed"]) * 2 > len(samples)
    return summary


def collect(paths, requested=None):
    allowed = os.sched_getaffinity(0)
    cpus = select_cpus(allowed, requested)
    samples = {}
    try:
        for cpu in cpus:
            os.sched_setaffinity(0, {cpu})
            samples[str(cpu)] = measure_cpu(paths)
    finally:
        os.sched_setaffinity(0, allowed)
    return dict(cpus=cpus, budgets_pct=BUDGETS, samples=samples, summary=summarize(samples))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("previous", type=Path)
    parser.add_argument("--cpus", type=int, nargs="+")
    parser.add_argument("--json", type=Path, default=Path("build/cpu-gate.json"))
    args = parser.parse_args()
    paths = dict(previous=args.previous.resolve(), current=ENGINES["ratty"])
    hashes = {role: sha256(path.read_bytes()).hexdigest() for role, path in paths.items()}
    if len(set(hashes.values())) != 2:
        parser.error("Use distinct native probes")
    report = collect(paths, args.cpus)
    report["binaries"] = hashes
    report["model"] = next((line.split(":", 1)[1].strip()
                            for line in Path("/proc/cpuinfo").read_text().splitlines()
                            if line.startswith("model name")), None)
    args.json.write_text(json.dumps(report, indent=2) + "\n")
    for name, row in report["summary"].items():
        print(name, row)
    failures = [name for name, row in report["summary"].items() if row["failed"]]
    if failures:
        raise SystemExit(f"Confirmed regressions on a majority of CPUs {failures}")


if __name__ == "__main__":
    main()
