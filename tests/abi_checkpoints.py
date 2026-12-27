"""Continue a native replay through ABI 1, then hand the resized session back."""
import argparse
from collections import Counter
import os
from random import Random
import struct
import sys

from checkpoints import ATOMS
from replay import ROOT, run

sys.path.insert(0, str(ROOT / "bindings/python"))
os.environ.setdefault("RATTY_LIBRARY", str(ROOT / "build/abi/libratty.so.1"))
from ratty import READER_VERSION, Terminal, pty_replies

# Keep OSC 7501 out of the generated stream. The CLI owns its status counter.
OPERATIONS = ATOMS + [
    b"\x1b[?2048h", b"\x1b[?2026h", b"\x1b[?2048l",
    b"\x1b_Ga=T,i=7,f=24,s=2,v=1,o=z;eJz7z8DA8J8BAAf+Af8=\x1b\\",
    b"\x1bPq#1;2;0;100;0~\x1b\\",
]
HEADER = struct.Struct("<IBQ")


def handoff(frame, size, body):
    _, status, replies = HEADER.unpack_from(frame)
    with Terminal.restore(frame[HEADER.size:]) as term:
        # Replay starts without pixel metrics and drains events after resizing.
        term.resize(*size, 0, 0)
        replies += sum(map(len, pty_replies(term.events())))
        if term.feed(body) != len(body):
            raise AssertionError("Short ABI feed for a bounded stream")
        replies += sum(map(len, pty_replies(term.events())))
        image = term.snapshot(1 << 20)
        version = term.state().snapshot_version
    return version, HEADER.pack(len(image), status, replies) + image


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--seed", type=int, default=20261223)
    parser.add_argument("--cases", type=int, default=512)
    parser.add_argument("--keep-going", action="store_true",
                        help="Report every continuation mismatch and exit unsuccessfully if any differ.")
    parser.add_argument("--round-trip-only", action="store_true",
                        help="Check snapshot exchange without asking the ABI to interpret new VT bytes.")
    parser.add_argument("--legacy-reader", type=int, choices=range(1, 6),
                        help="Require a specific older reader and verify its rejections separately.")
    args = parser.parse_args()
    if args.legacy_reader is not None and (not args.round_trip_only or READER_VERSION != args.legacy_reader):
        parser.error("--legacy-reader requires --round-trip-only and a matching ABI reader")
    if args.cases < 1:
        parser.error("Expected a positive case count")
    rng = Random(args.seed)
    if args.keep_going and args.round_trip_only:
        parser.error("--keep-going applies only to continuations")
    mismatches = 0
    versions = Counter()
    rejected = Counter()
    for index in range(args.cases):
        data = b"".join(rng.choices(OPERATIONS, k=45))
        cols, rows = rng.randint(1, 16), rng.randint(1, 8)
        size = rng.randint(1, 20), rng.randint(1, 10)
        start, stop = sorted([rng.randint(0, len(data)), rng.randint(0, len(data))])
        limit = rng.choice([0, 65536])
        dims = cols, rows, rng.choice([1, 7, 16384]), rng.choice([0, 1, 10])
        try:
            frame = run(data[:start], "--snapshot", "--image-limit", limit, *dims)
            if args.round_trip_only:
                required = struct.unpack_from("<H", frame, HEADER.size + 8)[0]
                if args.legacy_reader is not None and required > READER_VERSION:
                    try:
                        with Terminal.restore(frame[HEADER.size:]):
                            raise AssertionError("The old reader accepted a newer format")
                    except ValueError as error:
                        if str(error) != "Ratty status 2":
                            raise
                    # The sender must still be able to finish the session.
                    resumed = run(frame + data[start:], "--restore", "--dump")
                    if resumed != run(data, "--dump", "--image-limit", limit, *dims):
                        raise AssertionError("Resuming after a version rejection changed the dump")
                    rejected[required] += 1
                    continue
                # Isolate wire compatibility from fixes to VT behavior between releases.
                with Terminal.restore(frame[HEADER.size:]) as term:
                    image = term.snapshot(1 << 20)
                    version = term.state().snapshot_version
                if image != frame[HEADER.size:]:
                    raise AssertionError("ABI reserialization changed the checkpoint")
                resumed = run(frame[:HEADER.size] + image + data[start:], "--restore", "--dump")
                if resumed != run(data, "--dump", "--image-limit", limit, *dims):
                    raise AssertionError("Resuming a round-tripped checkpoint changed the dump")
                versions[version] += 1
                continue
            version, returned = handoff(frame, size, data[start:stop])
            native = "--restore", "--resize", *size
            if returned != run(frame + data[start:stop], *native, "--snapshot"):
                if not args.keep_going:
                    raise AssertionError("ABI checkpoint differs from native replay")
                print(f"Checkpoint mismatch seed={args.seed} {index=} {start=} {stop=}")
                mismatches += 1
                continue
            actual = run(returned + data[stop:], "--restore", "--dump")
            if actual != run(frame + data[start:], *native, "--dump"):
                if not args.keep_going:
                    raise AssertionError("Resumed dump differs from native replay")
                print(f"Dump mismatch seed={args.seed} {index=} {start=} {stop=}")
                mismatches += 1
                continue
            versions[version] += 1
        except Exception:
            print(f"seed={args.seed} {index=} {dims=} {limit=} {size=} {start=} {stop=} hex={data.hex()}")
            raise
    kind = "ABI round trips" if args.round_trip_only else "ABI checkpoints"
    if rejected:
        print(f"{sum(rejected.values())} expected version rejections (versions {dict(rejected)})")
    print(f"{sum(versions.values())} {kind} matched (seed {args.seed}, versions {dict(versions)})")
    if mismatches:
        raise SystemExit(f"{mismatches} of {args.cases} ABI continuations differed")


if __name__ == "__main__":
    main()
