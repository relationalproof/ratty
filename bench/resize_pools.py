"""Compare warmed vertical resize latency with and without scrollback."""
import argparse
from hashlib import sha256
import json
from math import ceil
import os
from pathlib import Path
from statistics import median

from paired import height_transitions
from probes import ENGINES, ROOT
from resize_bench import measure, workloads

SIZES = [(96, 16), (96, 40), (96, 26)]
SINGLE_ROW = [(96, 25), (96, 26), (96, 27), (96, 26)]
CASES = [("primary", 0, False), ("alternate", 0, True),
         ("scrollback", 1000, False), ("hidden-primary", 1000, True),
         ("saved", 1000, False), ("populated", 1000, False)]


def compare(previous, pairs, history, alternate, *, saved=False, populated=False, sizes=SIZES):
    data = next(workloads())[1] if populated else b"example\r\n" * 600
    if saved:
        # Save above the first shrink, then return the live cursor to the bottom.
        data += b"\x1b[4;6H\x1b7\x1b[26;1H"
    if alternate:
        data += b"\x1b[?1049h\x1b[Hheader"
    trials = []
    current = ENGINES["ratty"]
    for i in range(pairs):
        engines = {"previous": previous, "current": current}
        if i % 2:
            engines = dict(reversed(list(engines.items())))
        # measure checks every complete frame, including the restored primary.
        ns = measure(data, sizes, 31, history=history, engines=engines,
                     restore_cursor=saved)["ns"]
        trials.append(dict(first=next(iter(engines)),
                           **{role: dict(height_ns=values) for role, values in ns.items()}))

    summary = {}
    for key, metric in (("p50", median), ("p95", lambda v: sorted(v)[ceil(0.95 * len(v)) - 1])):
        a = [metric(t["current"]["height_ns"]) for t in trials]
        b = [metric(t["previous"]["height_ns"]) for t in trials]
        summary[key] = dict(current_ns=median(a), previous_ns=median(b),
                            change_pct=100 * (median(x / y for x, y in zip(a, b, strict=True)) - 1))
    return dict(history=history, alternate=alternate, saved=saved, input_sha256=sha256(data).hexdigest(),
                summary=summary,
                transitions=height_transitions(sizes, trials), trials=trials)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cpu", type=int, default=min(os.sched_getaffinity(0)))
    parser.add_argument("--pairs", type=int, default=10)
    parser.add_argument("--single-row", action="store_true",
                        help="Move the lower border one row at a time around the initial height")
    parser.add_argument("--case", action="append", choices=[name for name, *_ in CASES])
    parser.add_argument("--previous", type=Path, help="Use an earlier Ratty probe in place of libghostty-vt.")
    parser.add_argument("--json", type=Path, default=ROOT / "build/resize-pools.json")
    args = parser.parse_args()
    if args.pairs < 2 or args.pairs % 2:
        parser.error("Use a positive even number of pairs")
    os.sched_setaffinity(0, {args.cpu})
    previous = args.previous or ENGINES["ghostty"]
    paths = dict(current=ENGINES["ratty"], previous=previous)
    hashes = {key: sha256(path.read_bytes()).hexdigest() for key, path in paths.items()}
    if hashes["current"] == hashes["previous"]:
        parser.error("Use distinct probe builds")
    sizes = SINGLE_ROW if args.single_row else SIZES
    results = {}
    for name, history, alternate in CASES:
        if args.case and name not in args.case:
            continue
        result = compare(previous, args.pairs, history, alternate,
                        saved=name == "saved", populated=name == "populated", sizes=sizes)
        results[name] = result
        print(name, result["summary"], flush=True)
    report = dict(logical_cpu=args.cpu, pairs=args.pairs, sizes=sizes, binaries=hashes,
                  reference="Ratty" if args.previous else "libghostty-vt 1.0.0", cases=results)
    args.json.parent.mkdir(parents=True, exist_ok=True)
    args.json.write_text(json.dumps(report, indent=2) + "\n")
