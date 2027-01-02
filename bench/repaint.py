"""Compare batches of unchanged image repaints on one portable host."""
from hashlib import sha256
import json
import os
from pathlib import Path
import platform
import subprocess

from release_gate import BUDGETS, compare

CALLS = {"all": 1 << 20, "lower": 1 << 20, "typing": 8192, "last-all": 1 << 20, "last-lower": 1 << 20}


def collect(paths, run=subprocess.check_output):
    def measure(command, *, timeout):
        return run([*command, str(CALLS[command[1]])], timeout=timeout)

    cases = {}
    for name in CALLS:
        result = compare(name, measure, probes=paths)
        result["pixels_sha256"] = result.pop("snapshot_sha256")
        cases[name] = result
    if cases["all"]["pixels_sha256"] == cases["lower"]["pixels_sha256"]:
        raise ValueError("Expected different pixels for the two layer selections")
    if cases["all"]["pixels_sha256"] != cases["typing"]["pixels_sha256"]:
        raise ValueError("Typing changed the static layers")
    for name in ("all", "lower"):
        if cases["last-" + name]["pixels_sha256"] != cases[name]["pixels_sha256"]:
            raise ValueError(f"Retained layers changed {name} pixels")
    return cases


def main():
    cpu = None
    if hasattr(os, "sched_getaffinity"):
        cpu = max(os.sched_getaffinity(0))
        os.sched_setaffinity(0, {cpu})
    paths = {role: Path(f"build/repaint-{role}") for role in ("previous", "current")}
    cases = collect(paths)
    report = dict(system=platform.system(), machine=platform.machine(), cpu=cpu,
                  binaries={k: sha256(p.read_bytes()).hexdigest() for k, p in paths.items()},
                  calls_per_batch=CALLS, budgets_pct=BUDGETS, cases=cases)
    Path("build/repaint.json").write_text(json.dumps(report, indent=2) + "\n")
    for name, case in cases.items():
        print(name, case["attempts"][-1]["stats"])


if __name__ == "__main__":
    main()
