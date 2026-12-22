"""Paired paint times, damage, and private memory for Ratty's CPU compositor."""
import argparse
from hashlib import sha256
import json
from math import ceil
import os
from pathlib import Path
from statistics import median
from struct import unpack

from pixels import equal_pixels, render
from probes import ENGINES, ROOT, session
from test_graphics import image, packet

WIDTH, HEIGHT = 480, 256
SCENES = ("static", "move", "overlap", "replace")
FIELDS = ("limit", "decoded_bytes", "pending_bytes", "images", "frames", "placements")
BITMAP = bytes(range(256)) * 64


def usage(probe):
    return dict(zip(FIELDS, unpack("<6Q", probe(b"U", host_input=True)[2]), strict=True))


def private_kib(probe):
    lines = Path(f"/proc/{probe.pid}/smaps_rollup").read_text().splitlines()
    values = [int(line.split()[1]) for line in lines if line.startswith(("Private_Clean:", "Private_Dirty:"))]
    if len(values) != 2:
        raise RuntimeError("Missing private memory counters")
    return sum(values)


def memory():
    with session("ratty") as probe:
        image(probe, 0)
        probe((60, 16, 8, 16))
        usage(probe)
        before = private_kib(probe)
        for i in range(1, 257):
            probe(packet(f"a=t,i={i},s=64,v=64", BITMAP))
        active = usage(probe)
        allocated = private_kib(probe)
        probe(packet("a=d,d=R,x=1,y=256"))
        after = usage(probe)
        if active != dict(limit=10_000_000, decoded_bytes=4 << 20, pending_bytes=0,
                          images=256, frames=256, placements=0) or any(after[k] for k in FIELDS[1:]):
            raise AssertionError((active, after))
        return dict(before_kib=before, active_kib=allocated, released_kib=private_kib(probe),
                    delta_kib=allocated-before, retained=active, released=after)


def scene(name, runs):
    times = {"full": [], "incremental": []}
    areas = []
    digest = sha256()
    with session("ratty") as probe:
        image(probe, 0)
        probe((60, 16, 8, 16))
        probe(packet("a=T,i=1,s=64,v=64,c=60,r=16,C=1,z=-1", BITMAP))
        probe(packet("a=T,i=2,p=1,s=64,v=64,c=8,r=2,C=1", BITMAP[::-1]))
        if name == "overlap":
            probe(packet("a=T,i=3,s=64,v=64,c=60,r=16,C=1,z=1", BITMAP))
        for i in range(runs + 1):
            if name in ("move", "overlap"):
                probe(f"\x1b[{1+i%15};{1+i*7%53}H".encode() + packet("a=p,i=2,p=1,c=8,r=2,C=1"))
            elif name == "replace":
                probe(packet("a=f,i=1,r=1,X=1,s=64,v=64", BITMAP if i % 2 else BITMAP[::-1]))
            frames = {}
            for mode in (list(times) if i % 2 else reversed(times)):
                ns, _, area, pixels = render(probe, WIDTH, HEIGHT, incremental=mode == "incremental")
                frames[mode] = pixels
                if i:
                    times[mode].append(ns)
                    if mode == "incremental":
                        areas.append(area)
            equal_pixels(frames["full"], frames["incremental"], WIDTH, (name, i))
            digest.update(frames["full"])
        if name == "static" and any(areas):
            raise AssertionError("An unchanged layer was repainted")
        if name in ("move", "overlap") and not all(0 < n < WIDTH * HEIGHT for n in areas):
            raise AssertionError("The moving layer must cause local damage")
        if name == "replace" and any(n != WIDTH * HEIGHT for n in areas):
            raise AssertionError("Missing full-layer damage")
        stats = {k: dict(p50=median(v), p95=sorted(v)[ceil(len(v)*0.95)-1]) for k, v in times.items()}
        return dict(sha256=digest.hexdigest(), ns=times, summary_ns=stats, damaged_pixels=areas,
                    usage=usage(probe))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--cpu", type=int, default=min(os.sched_getaffinity(0)))
    parser.add_argument("--runs", type=int, default=31)
    parser.add_argument("--json", type=Path, default=ROOT / "build/graphics-bench.json")
    args = parser.parse_args()
    if args.runs < 1:
        parser.error("Expected at least one measured sample")
    os.sched_setaffinity(0, {args.cpu})
    cpu = next(line.split(":", 1)[1].strip() for line in Path("/proc/cpuinfo").read_text().splitlines()
               if line.startswith("model name"))
    scenes = {name: scene(name, args.runs) for name in SCENES}
    for name, data in scenes.items():
        a, b = data["summary_ns"].values()
        print(f"{name} full {a['p50']/1000:.2f} µs, incremental {b['p50']/1000:.2f} µs")
    trials = [memory() for _ in range(3)]
    report = dict(cpu=cpu, logical_cpu=args.cpu, size=[WIDTH, HEIGHT], runs=args.runs,
                  binary=sha256(ENGINES["ratty"].read_bytes()).hexdigest(),
                  scenes=scenes, memory=trials, median_delta_kib=median(t["delta_kib"] for t in trials))
    args.json.parent.mkdir(parents=True, exist_ok=True)
    args.json.write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
