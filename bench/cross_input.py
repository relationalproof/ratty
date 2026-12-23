"""Replay the public input corpus without requiring Ghostty on each target."""
import argparse
from collections import Counter
from hashlib import sha256
import io
import json
from pathlib import Path
import struct
import subprocess

from input_check import sessions
from probes import ENGINES, ROOT


def capture(binary):
    # Buffer one session at a time. communicate() drains both pipes on Windows.
    counts = Counter()
    results = {}
    for group, mode, events in sessions():
        stream = bytearray()
        setup = 0
        if group == "mouse":
            stream.extend(struct.pack("<I4H", 0xffffffff, 320, 26, 10, 21))
            setup += 1
        if mode:
            stream.extend(struct.pack("<I", len(mode)) + mode)
            setup += 1
        count = 0
        for event in events:
            stream.extend(struct.pack("<I", 0x80000000 | len(event)) + event)
            count += 1
        stream.extend(bytes(4))
        response = io.BytesIO(subprocess.check_output(
            [binary, "--frames"], input=bytes(stream), timeout=30))
        digest = sha256(stream)
        for _ in range(setup + count):
            # Discard machine-specific timing, retaining all payload boundaries.
            _, _, size = struct.unpack("<QQI", response.read(20))
            data = response.read(size)
            if len(data) != size:
                raise ValueError(f"Truncated {group} response")
            digest.update(struct.pack("<I", size))
            digest.update(data)
        if response.read(1):
            raise ValueError(f"Trailing data in {group} response")
        name = f"{group}/{mode.hex()}"
        if name in results:
            raise ValueError(f"Duplicate session {name}")
        results[name] = digest.hexdigest()
        counts[group] += count
    if counts != json.loads((ROOT / "bench/input_counts.json").read_text()):
        raise AssertionError(counts)
    print(f"{sum(counts.values())} input events in {len(results)} sessions")
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--probe", type=Path, default=ENGINES["ghostty"])
    parser.add_argument("--record", action="store_true")
    args = parser.parse_args()
    baseline = ROOT / "bench/input_reference.json"
    if args.record and args.probe != ENGINES["ghostty"]:
        parser.error("Only the reference probe can record fixtures")
    actual = capture(args.probe)
    if args.record:
        baseline.write_text(json.dumps(actual, indent=2) + "\n")
    else:
        expected = json.loads(baseline.read_text())
        if actual != expected:
            raise AssertionError([k for k in actual.keys() | expected.keys()
                                  if actual.get(k) != expected.get(k)])
        print("All setup frames and encoded input matched the libghostty-vt reference")


if __name__ == "__main__":
    main()
