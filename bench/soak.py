"""Exercise long-lived terminal state with real PTY traffic and image churn."""
import argparse
import json
import os
from pathlib import Path
import select
import termios

from graphics_bench import usage
from measure import resident_kib
from pixels import render
from probes import ROOT, replies, session
from test_graphics import image, packet
from test_pty import raw_pair


def transfer(source, destination, payload):
    if os.write(source, payload) != len(payload):
        raise RuntimeError("Short PTY write")
    result = bytearray()
    while len(result) < len(payload):
        if not select.select([destination], [], [], 5)[0]:
            raise TimeoutError("Missing PTY bytes")
        result.extend(os.read(destination, len(payload) - len(result)))
    if result != payload:
        raise RuntimeError("Unexpected PTY data")
    return bytes(result)


def terminal(cycles):
    memory = {}
    with raw_pair() as (master, slave), session("ratty") as a, session("ghostty") as b:
        for i in range(cycles):
            if i % 100 == 0:
                cols, rows = [(16, 4), (20, 6), (24, 5)][(i // 100) % 3]
                termios.tcsetwinsize(master, (rows, cols))
                if termios.tcgetwinsize(slave) != (rows, cols) or a((cols, rows))[2] != b((cols, rows))[2]:
                    raise AssertionError(("resize", i))
            screen = {10: b"\x1b[?1049h", 40: b"\x1b[?1049l"}.get(i % 100, b"")
            payload = screen + f"\r\n{i:08d} 界\x1b[6n".encode()
            data = transfer(slave, master, payload)
            raw = a(data)[2]
            if raw != b(data)[2]:
                raise AssertionError(("frame", i))
            end = 4 + int.from_bytes(raw[:4], "little")
            writes = replies(raw[4:end])
            if len(writes) != 1 or not writes[0].endswith(b"R"):
                raise AssertionError(("reply", i, writes))
            transfer(master, slave, writes[0])
            if i % 1000 == 99 or i + 1 == cycles:
                if a(b"V", host_input=True)[2] != raw[end:]:
                    raise AssertionError(("restore", i))
                memory[i + 1] = resident_kib(a.pid)
    return memory


def graphics(cycles):
    memory = {}
    with session("ratty") as probe:
        image(probe, 0)
        probe((4, 2, 4, 8))
        for i in range(cycles):
            key = i + 1
            color = bytes((i % 256, 127, 3, 255))
            probe(packet(f"a=T,i={key},s=16,v=16,c=4,r=2,C=1", color * 256))
            if render(probe, 16, 16, incremental=True)[3] != color * 256:
                raise AssertionError(("paint", i))
            probe(packet(f"a=d,d=I,i={key}"))
            if render(probe, 16, 16, incremental=True)[3] != bytes(1024):
                raise AssertionError(("clear", i))
            live = usage(probe)
            if any(v for k, v in live.items() if k != "limit"):
                raise AssertionError(("retained", i, live))
            if i % 1000 == 99 or i + 1 == cycles:
                memory[i + 1] = resident_kib(probe.pid)
    return memory


def growth(samples, budget=1024):
    """Bound peak private memory growth after the first sampled warmup."""
    values = list(samples.values())
    if not values or min(values) <= 0:
        raise ValueError("Missing private memory measurements")
    delta = max(values) - values[0]
    return dict(start_kib=values[0], peak_kib=max(values), final_kib=values[-1],
                growth_kib=delta, budget_kib=budget, exceeded=delta > budget)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--cycles", type=int, default=50000)
    p.add_argument("--json", type=Path, default=ROOT / "build/soak.json")
    args = p.parse_args()
    if not 1 <= args.cycles <= 10000000:
        p.error("Expected 1 to 10000000 cycles")
    result = dict(cycles=args.cycles, pty_private_kib=terminal(args.cycles),
                  graphics_private_kib=graphics(args.cycles))
    result["memory"] = {key: growth(result[key + "_private_kib"]) for key in ("pty", "graphics")}
    args.json.write_text(json.dumps(result, indent=2) + "\n")
    for name, row in result["memory"].items():
        print(name, "peak private growth (KiB)", row["growth_kib"], "budget", row["budget_kib"])
    if any(row["exceeded"] for row in result["memory"].values()):
        raise SystemExit("Private memory growth exceeded the soak budget")
    print(args.cycles, "PTY round trips and image lifecycles passed")


if __name__ == "__main__":
    main()
