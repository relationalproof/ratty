"""Measure compact ABI reads on Linux. Optionally alternate a prior ABI 1 build."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import statistics
import subprocess

from probes import ROOT


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--previous", type=Path, help="Directory containing the previous libratty.so.1")
    parser.add_argument("--cpu", type=int, default=min(os.sched_getaffinity(0)))
    parser.add_argument("--runs", type=int, default=7)
    parser.add_argument("--json", type=Path, default=ROOT / "build/cell-reads.json")
    args = parser.parse_args()
    if args.runs < 1:
        parser.error("Expected at least one trial")
    os.sched_setaffinity(0, {args.cpu})
    current = ROOT / "build/abi"
    exe = ROOT / "build/cell_reads"
    subprocess.run(["cc", "-O2", "-std=c11", "-Wall", "-Wextra", "-Werror", "-I", current,
                    ROOT / "bench/cell_reads.c", "-L", current, "-lratty", "-o", exe], check=True)
    libs = {"current": current}
    if args.previous:
        libs["previous"] = args.previous.resolve()
    hashes = {k: sha256((v / "libratty.so.1").read_bytes()).hexdigest() for k, v in libs.items()}
    trials = {k: [] for k in libs}
    for i in range(args.runs):
        for name in list(libs)[::1 if i % 2 == 0 else -1]:
            env = dict(os.environ, LD_LIBRARY_PATH=str(libs[name]))
            row = json.loads(subprocess.check_output([exe], env=env, timeout=30))
            if (row["samples"], row["checksum"]) != (8192, 347346606):
                raise SystemExit(f"Unexpected cell contents in {name}")
            trials[name].append(row)
    medians = {name: {key: statistics.median(row[key] for row in rows)
                      for key in ("p50_ns", "p95_ns", "growth_kib")} for name, rows in trials.items()}
    cpu = next(line.split(":", 1)[1].strip() for line in Path("/proc/cpuinfo").read_text().splitlines()
               if line.startswith("model name"))
    report = dict(cpu=cpu, logical_cpu=args.cpu, hashes=hashes, medians=medians, trials=trials)
    args.json.write_text(json.dumps(report, indent=2) + "\n")
    print("Cell read medians", medians)


if __name__ == "__main__":
    main()
