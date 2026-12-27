"""Compare adjacent native releases on one Linux CPU, including a live PTY."""
import argparse
from hashlib import sha256
import json
from math import ceil, isfinite
import os
from pathlib import Path
from statistics import median
from unittest.mock import patch

from graphics_bench import SCENES, scene
from measure import MIB, workloads
from probes import ENGINES, run
from release_gate import PAIRS, BUDGETS, assess


def evaluate(pairs):
    if len(pairs) != PAIRS:
        raise ValueError("Incomplete native comparison")
    metrics = set(pairs[0].get("previous", {}))
    if not metrics:
        raise ValueError("Missing native metrics")
    changes = {key: [] for key in sorted(metrics)}
    for i, pair in enumerate(pairs):
        order = ["current", "previous"] if i % 2 else ["previous", "current"]
        if list(pair) != order or any(set(row) != metrics for row in pair.values()):
            raise ValueError("Inconsistent native sample or starting order")
        for key in changes:
            old, new = pair["previous"][key], pair["current"][key]
            if not all(isfinite(x) and x > 0 for x in (old, new)):
                raise ValueError(f"Invalid native time for {key}")
            changes[key].append(100 * (new - old) / old)
    return {key: assess(values, BUDGETS["p95" if key.endswith("_p95") else "p50"])
            for key, values in changes.items()}


def compare(name, trial):
    attempts = []
    signature = None
    for _ in range(2):
        pairs = []
        for i in range(PAIRS):
            observed, pair = trial(bool(i % 2))
            if not observed or (signature is not None and observed != signature):
                raise ValueError(f"{name} output changed across trials")
            signature = observed
            pairs.append(pair)
        stats = evaluate(pairs)
        if attempts and stats.keys() != attempts[0]["stats"].keys():
            raise ValueError("Native confirmation metrics changed")
        attempts.append(dict(pairs=pairs, stats=stats))
        failed = [key for key in stats if all(a["stats"][key]["flagged"] for a in attempts)]
        if not failed:
            break
    return dict(signature=signature, attempts=attempts, failed=failed)


def adjacent(paths, swap, measure):
    pair = {}
    signatures = set()
    for role in (reversed(paths) if swap else paths):
        with patch.dict(ENGINES, ratty=paths[role]):
            digest, pair[role] = measure()
            signatures.add(digest)
    if len(signatures) != 1:
        raise ValueError("Native output differs between releases")
    return signatures.pop(), pair


def graphics(name):
    result = scene(name, 31)
    # Include damage and retained storage as well as the final pixel stream.
    checks = [result[k] for k in ("sha256", "damaged_pixels", "usage")]
    signature = sha256(json.dumps(checks, sort_keys=True).encode()).hexdigest()
    return signature, {f"{path}_{key}": ns for path, stats in result["summary_ns"].items()
                       for key, ns in stats.items()}


def live(paths, swap):
    # Load the optional Cairo and Pango dependencies only for the PTY trial.
    from version_pair import trial
    data = trial(paths["previous"], paths["current"], swap)
    session = data["neovim"]
    signature = [session[k] for k in ("input_sha256", "frames_sha256", "pixels_sha256")]
    signature.append(data["height"]["sha256"])
    pair = {}
    for role in (reversed(paths) if swap else paths):
        times = sorted(data["height"]["ns"][role])
        pair[role] = dict(height_p50=median(times), height_p95=times[ceil(len(times) * .95) - 1])
        for field in ("feed", "total"):
            for metric in BUDGETS:
                pair[role][f"neovim_{field}_{metric}"] = session["summary_ns"][role][field][metric]
    return signature, pair


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("previous", type=Path)
    parser.add_argument("--cpu", type=int, default=max(os.sched_getaffinity(0)))
    parser.add_argument("--json", type=Path, default=Path("build/native-gate.json"))
    args = parser.parse_args()
    os.sched_setaffinity(0, {args.cpu})
    paths = dict(previous=args.previous.resolve(), current=ENGINES["ratty"])
    hashes = {key: sha256(path.read_bytes()).hexdigest() for key, path in paths.items()}
    if len(set(hashes.values())) != 2:
        parser.error("Use distinct native probes")
    results = {}

    def check(name, trial):
        result = compare(name, trial)
        results[name] = result
        print(name, len(result["attempts"]), result["attempts"][-1]["stats"], flush=True)

    for history in (0, 1000):
        for chunk in (64, 16384):
            for name, data in workloads(4 * MIB):
                def feed():
                    elapsed, frame = run("ratty", data, chunk, history)
                    return sha256(frame).hexdigest(), dict(feed=elapsed)
                check(f"{history}-{chunk}-{name}", lambda swap: adjacent(paths, swap, feed))
    for name in SCENES:
        check(name, lambda swap: adjacent(paths, swap, lambda: graphics(name)))
    check("live", lambda swap: live(paths, swap))
    report = dict(cpu=args.cpu, binaries=hashes, budgets_pct=BUDGETS, cases=results)
    args.json.write_text(json.dumps(report, indent=2) + "\n")
    failed = {name: r["failed"] for name, r in results.items() if r["failed"]}
    if failed:
        raise SystemExit(f"Confirmed native regressions {failed}")


if __name__ == "__main__":
    main()
