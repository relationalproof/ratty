"""Benchmark the shared probe loop and resident private memory on Linux."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import random
import select
from statistics import median
import subprocess

from probes import ENGINES, ROOT, decode, differences, run

MIB = 1 << 20


def workloads(size):
    patterns = {
        "ascii": b"0123456789abcdef" * 6,
        "log": b"2026-12-20 21:12:00 INFO build finished in 2.30 seconds\r\n",
        "cjk": "正在執行測試，請稍候。\x1b[32m完成\x1b[0m\r\n".encode(),
        "redraw": b"\r\x1b[2K\x1b[36mRunning\x1b[0m [##########.........] 53%",
        "short": b"ok\r\n",
        "rgb": b"\x1b[38;2;20;240;10mResult: \x1b[1mOK\x1b[0m\r\n",
    }
    for key, pattern in patterns.items():
        yield key, pattern * (size // len(pattern))


def sample(data, chunk, runs, history=0):
    samples = {name: [] for name in ENGINES}
    order = list(ENGINES)
    frames = {}
    for i in range(runs + 1):
        for name in order:
            ns, frame = run(name, data, chunk, history=history)
            if ns <= 0 or frames.setdefault(name, frame) != frame:
                raise RuntimeError(f"Unstable output or invalid time for {name}")
            if i:
                samples[name].append(ns)
        order.reverse()
    views = {k: decode(v) for k, v in frames.items()}
    diff = differences(views["ratty"], views["ghostty"])
    if diff or any(v["history"] > history for v in views.values()):
        raise RuntimeError(f"Workload output mismatch or history limit exceeded: {diff}")
    rates = {k: len(data) / MIB * 1e9 / median(v) for k, v in samples.items()}
    return dict(bytes=len(data), retained_rows=views["ratty"]["history"], sha256=sha256(data).hexdigest(), ns=samples,
                median_mib_s=rates, ghostty_over_ratty=rates["ghostty"] / rates["ratty"])


def private_kib(proc):
    if not select.select([proc.stdout], [], [], 30)[0] or proc.stdout.readline() != b"ready\n":
        raise RuntimeError("Memory sampling handshake failed")
    return resident_kib(proc.pid)


def resident_kib(pid):
    fields = Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines()
    values = [int(line.split()[1]) for line in fields if line.startswith(("Private_Clean:", "Private_Dirty:"))]
    if len(values) != 2:
        raise RuntimeError("Missing private memory counters")
    return sum(values)


def memory(name, data, panes):
    cmd = [ENGINES[name], "16384", str(panes), str(len(data)), "1000"]
    with subprocess.Popen(cmd, stdin=-1, stdout=-1) as proc:
        try:
            proc.stdin.write(data)
            proc.stdin.flush()
            before = private_kib(proc)
            proc.stdin.write(b"x")
            proc.stdin.flush()
            active = private_kib(proc)
            raw, _ = proc.communicate(b"x", timeout=30)
            if proc.returncode:
                raise RuntimeError(f"{name} memory probe failed")
        finally:
            if proc.poll() is None:
                proc.kill()
    return (active - before) / panes, decode(raw.split(b"\n", 1)[1])


def measure_memory(panes):
    rng = random.Random(7501)
    data = b"".join(bytes(rng.choices(range(32, 127), k=80)) + b"\r\n" for _ in range(600))
    records = {}
    for key, stream in (("empty", b""), ("varied", data)):
        samples = {k: [] for k in ENGINES}
        reference = None
        for _ in range(3):
            for name in ENGINES:
                kib, view = memory(name, stream, panes)
                if reference is None:
                    reference = view
                if view != reference or view["history"] != (575 if stream else 0):
                    raise RuntimeError(f"Inconsistent state for {name} in {key}")
                samples[name].append(kib)
        medians = {name: median(seq) for name, seq in samples.items()}
        records[key] = dict(kib_per_pane=samples, median_kib=medians, history=reference["history"])
        print(key, "private KiB per pane", medians, flush=True)
    return records


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--cpu", type=int, default=min(os.sched_getaffinity(0)))
    parser.add_argument("--runs", type=int, default=7)
    parser.add_argument("--mib", type=int, default=4)
    parser.add_argument("--history", type=int, choices=(0, 1000), default=0)
    parser.add_argument("--chunk", type=int, default=16384)
    parser.add_argument("--panes", type=int, default=32)
    parser.add_argument("--json", type=Path, default=ROOT / "build/measurements.json")
    args = parser.parse_args()
    if not (1 <= args.mib <= 16 and args.runs >= 1 and args.chunk > 0 and 2 <= args.panes <= 64):
        parser.error("Use 1-16 MiB, positive runs and chunk size, and 2-64 panes")
    os.sched_setaffinity(0, {args.cpu})
    cpu = next(s.split(":", 1)[1].strip() for s in Path("/proc/cpuinfo").read_text().splitlines()
               if s.startswith("model name"))
    report = dict(cpu=cpu, logical_cpu=args.cpu, chunk=args.chunk, runs=args.runs,
                  panes=args.panes, warmups=1, throughput_history=args.history, memory_history=1000,
                  binaries={k: sha256(v.read_bytes()).hexdigest() for k, v in ENGINES.items()},
                  memory=measure_memory(args.panes), workloads={})
    for name, data in workloads(args.mib * MIB):
        result = sample(data, args.chunk, args.runs, args.history)
        report["workloads"][name] = result
        rates = result["median_mib_s"]
        print(f"{name:8} Ratty {rates['ratty']:8.1f}  Ghostty {rates['ghostty']:8.1f} MiB/s", flush=True)
    args.json.parent.mkdir(parents=True, exist_ok=True)
    args.json.write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
