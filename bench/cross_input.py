"""Replay the public input corpus without requiring Ghostty on each target."""
import argparse
from collections import Counter
from hashlib import sha256
import io
import json
from pathlib import Path
import struct
import subprocess
import sys

from input_check import sessions
from probes import ENGINES, ROOT


def encoded(term, event):
    if event[:1] == b"K":
        return term.key(*struct.unpack_from("<5BI", event, 1), event[10:].decode())
    if event[:1] == b"M":
        return term.mouse(*struct.unpack_from("<4Bii", event, 1))
    if event[:1] == b"F":
        return term.focus(event[1])
    if event[:1] == b"P":
        return term.paste(event[1:])
    raise ValueError(event)


def binding_digest(group, mode, events):
    from ratty import Terminal

    digest = sha256()
    with Terminal(96, 26) as term:
        if group == "mouse":
            term.resize(320, 26, 10, 21)
        if mode and term.feed(mode) != len(mode):
            raise AssertionError("Short ABI mode setup")
        term.events()
        for event in events:
            data = encoded(term, event)
            digest.update(struct.pack("<I", len(data)))
            digest.update(data)
    return digest.hexdigest()


def capture(binary, abi=False):
    # Buffer one session at a time. communicate() drains both pipes on Windows.
    counts = Counter()
    results = {}
    for group, mode, events in sessions():
        name = f"{group}/{mode.hex()}"
        if name in results:
            raise ValueError(f"Duplicate session {name}")
        if abi:
            batch = list(events)
            results[name] = binding_digest(group, mode, batch)
            counts[group] += len(batch)
            continue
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
        encoded_only = sha256()
        for index in range(setup + count):
            # Discard machine-specific timing, retaining all payload boundaries.
            _, _, size = struct.unpack("<QQI", response.read(20))
            data = response.read(size)
            if len(data) != size:
                raise ValueError(f"Truncated {group} response")
            record = struct.pack("<I", size) + data
            digest.update(record)
            if index >= setup:
                encoded_only.update(record)
        if response.read(1):
            raise ValueError(f"Trailing data in {group} response")
        results[name] = dict(session=digest.hexdigest(), encoded=encoded_only.hexdigest())
        counts[group] += count
    if counts != json.loads((ROOT / "bench/input_counts.json").read_text()):
        raise AssertionError(counts)
    print(f"{sum(counts.values())} input events in {len(results)} sessions")
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group()
    source.add_argument("--probe", type=Path, default=ENGINES["ghostty"])
    source.add_argument("--abi", action="store_true")
    parser.add_argument("--record", action="store_true")
    args = parser.parse_args()
    baseline = ROOT / "bench/input_reference.json"
    if args.record and (args.abi or args.probe != ENGINES["ghostty"]):
        parser.error("Only the reference probe can record fixtures")
    if args.abi:
        sys.path.insert(0, str(ROOT / "bindings/python"))
    actual = capture(args.probe, args.abi)
    if args.record:
        baseline.write_text(json.dumps(actual, indent=2) + "\n")
    else:
        expected = json.loads(baseline.read_text())
        if args.abi:
            expected = {name: values["encoded"] for name, values in expected.items()}
        if actual != expected:
            raise AssertionError([k for k in actual.keys() | expected.keys()
                                  if actual.get(k) != expected.get(k)])
        print("ABI" if args.abi else "Probe", "matched the libghostty-vt input reference")


if __name__ == "__main__":
    main()
