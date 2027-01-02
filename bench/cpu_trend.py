"""Compare CPU gate reports across releases without mixing unrelated hosts."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
from statistics import median

from cpu_gate import BUDGETS, summarize
from native_gate import evaluate


BASELINE = Path(__file__).parent / "results/v0.32.0/cpu-gate.json"
# Only this published gate predates model recording. Its companion regression
# report identifies the processor used by the same compatibility job.
LEGACY_SHA = "48889a66db80c125afa207b4d5757b29435c6c3e3aae26bd753a1c2b979a5f22"
PUBLISHED = {
    BASELINE: LEGACY_SHA,
    BASELINE.parents[1] / "v0.33.0/cpu-gate.json":
        "f69f9eaefc26a095998cf8e6f1667cebdee580cc6da196bc8c61c5da06ab2e1a",
    BASELINE.parents[1] / "v0.34.0/cpu-gate.json":
        "1b81dc0758541760e62d84b8782575bbda648076a133d5d1f7f6960494200501",
    BASELINE.parents[1] / "v0.35.0/cpu-gate.json":
        "711ac790a389f6b221423fb60ecf75630a1476bc7ce52ccea92f24f0d159ad0c",
    BASELINE.parents[1] / "v0.36.0/cpu-gate.json":
        "415d555d8264869d772c3cf0d5063edb50140b7ef4eccadc3d75f9010e9dd5ba",
    BASELINE.parents[1] / "v0.37.0/cpu-gate.json":
        "4d206d9db74d3972018706c1d37bf8a4a05dba5830d9a83ff21a78cd8226f574",
    BASELINE.parents[1] / "v0.38.0/cpu-gate.json":
        "11993821f113310b5a9e2c3f4dc2d656f6fdd85bfca32c61ab399355d62f5110",
    BASELINE.parents[1] / "v0.39.0/cpu-gate.json":
        "a34147e0d4eeb2e0024ab1f9b2519bbfa5ae6adffc1a91b5d511b7a43bb894cd",
    BASELINE.parents[1] / "v0.40.0/cpu-gate.json":
        "9c97645da278ba107aed0ffb9c4c5ee862daf5001d614f72428f6b66bc710d1f",
}
HEIGHT = {"height_p50", "height_p95", "to_16_p95", "to_26_p95", "to_40_p95"}
EXPECTED = {f"short-{history}-{chunk}": {"feed"}
            for history in (0, 1000) for chunk in (64, 16384)}
EXPECTED.update(populated=HEIGHT, scrollback=HEIGHT)


def digest(value):
    if not isinstance(value, str) or not re.fullmatch("[0-9a-f]{64}", value):
        raise ValueError("Invalid SHA-256 digest")
    return value


def read_report(path):
    raw = path.read_bytes()
    source = sha256(raw).hexdigest()
    report = json.loads(raw)
    if path in PUBLISHED and source != PUBLISHED[path]:
        raise ValueError(f"Unexpected {path.parent.name} baseline digest")
    if source == LEGACY_SHA:
        report["model"] = "AMD EPYC 9V74 80-Core Processor"
    model = report.get("model")
    if model is not None and (not isinstance(model, str) or not model.strip()):
        raise ValueError("Invalid CPU model")
    cpus = report["cpus"]
    samples = report["samples"]
    if (not cpus or any(type(cpu) is not int or cpu < 0 for cpu in cpus)
            or len(set(cpus)) != len(cpus) or list(map(str, cpus)) != list(samples)
            or report["budgets_pct"] != BUDGETS):
        raise ValueError("Invalid CPU list or budgets")
    binaries = report["binaries"]
    if (set(binaries) != {"previous", "current"}
            or digest(binaries["previous"]) == digest(binaries["current"])):
        raise ValueError("Expected distinct binaries")

    metrics = {}
    for cpu, cases in samples.items():
        if cases.keys() != EXPECTED.keys():
            raise ValueError("Unexpected workload set")
        for name, case in cases.items():
            signature = digest(case["signature"])
            attempts = case["attempts"]
            flagged = EXPECTED[name].copy()
            if len(attempts) not in (1, 2):
                raise ValueError("Invalid attempt count")
            for attempt in attempts:
                pairs = attempt["pairs"]
                stats = evaluate(pairs)
                if not flagged or stats.keys() != EXPECTED[name] or stats != attempt["stats"]:
                    raise ValueError("Invalid confirmation or timing statistics")
                flagged &= {k for k, stat in stats.items() if stat["flagged"]}
            if (flagged and len(attempts) != 2) or sorted(flagged) != case["failed"]:
                raise ValueError("Missing or inconsistent confirmation")
            # Follow the gate's final attempt. Each CPU contributes one median.
            for key in stats:
                row = metrics.setdefault(f"{name}/{key}", dict(signature=signature, cpus={}))
                row["cpus"][cpu] = {role: median(pair[role][key] for pair in pairs)
                                    for role in ("previous", "current")}
    summary = summarize(samples)
    if summary != report["summary"]:
        raise ValueError("Inconsistent CPU summary")
    for name, row in metrics.items():
        row["paired_pct"] = summary[name]["median_pct"]
        for role in ("previous", "current"):
            row[role + "_ns"] = median(cpu[role] for cpu in row["cpus"].values())
    return dict(source_sha256=source, model=model, binaries=binaries, metrics=metrics)


def trend(reports):
    if len(reports) < 2:
        raise ValueError("Provide at least two CPU gate reports")
    links = []
    for old, new in zip(reports, reports[1:]):
        same_model = bool(old["model"]) and old["model"] == new["model"]
        shared_probe = old["binaries"]["current"] == new["binaries"]["previous"]
        metrics = {}
        for name, after in new["metrics"].items():
            before = old["metrics"][name]
            same_output = before["signature"] == after["signature"]

            def change(role):
                if same_model and shared_probe and same_output:
                    return 100 * (after[role + "_ns"] / before["current_ns"] - 1)
                return None

            metrics[name] = dict(same_output=same_output, anchor_change_pct=change("previous"),
                                 elapsed_change_pct=change("current"))
        links.append(dict(same_model=same_model, shared_probe=shared_probe, metrics=metrics))
    # Preserve every contiguous comparison even if a runner change prevents
    # a single percentage from spanning the complete release history.
    ranges = {}
    cumulative = {}
    for name in reports[0]["metrics"]:
        spans = ranges[name] = []
        start = 0
        for end in range(len(reports)):
            if end < len(links) and links[end]["metrics"][name]["elapsed_change_pct"] is not None:
                continue
            if end > start:
                first = reports[start]["metrics"][name]["current_ns"]
                last = reports[end]["metrics"][name]["current_ns"]
                spans.append(dict(first_report=start, last_report=end,
                                  elapsed_change_pct=100 * (last / first - 1)))
            start = end + 1
        complete = spans and spans[0]["first_report"] == 0 and spans[0]["last_report"] == len(links)
        cumulative[name] = spans[0]["elapsed_change_pct"] if complete else None
    return dict(reports=reports, links=links, cumulative_elapsed_pct=cumulative,
                comparable_ranges=ranges)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reports", type=Path, nargs="*",
                        help="Gate reports in chronological order, including the baseline")
    parser.add_argument("--json", type=Path, default=Path("build/cpu-trend.json"))
    args = parser.parse_args()
    paths = args.reports or [*PUBLISHED, Path("build/cpu-gate.json")]
    result = trend([read_report(path) for path in paths])
    args.json.write_text(json.dumps(result, indent=2) + "\n")
    for i, link in enumerate(result["links"]):
        count = sum(r["elapsed_change_pct"] is not None for r in link["metrics"].values())
        print(paths[i], paths[i + 1], count, "comparable metrics")


if __name__ == "__main__":
    main()
