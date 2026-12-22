"""Run disjoint ranges of differential sessions on long-lived pairs of probes."""
import argparse
from concurrent.futures import ProcessPoolExecutor
from contextlib import nullcontext
from hashlib import sha256
import json
from pathlib import Path

import fuzz
from geometry import compare_steps
from measure import resident_kib
from probes import ENGINES, ROOT, session


def partitions(cases, jobs):
    if not 1 <= jobs <= min(cases, 64):
        raise ValueError("Expected at least one case per worker and at most 64 workers")
    return [(cases * i // jobs, cases * (i + 1) // jobs) for i in range(jobs)]


def shard(args):
    start, stop, seed, output = args
    samples = {}
    with session("ratty") as a, session("ghostty") as b:
        pair = {"ratty": a, "ghostty": b}

        def restart(name, history, chunk):
            pair[name].restart(history, chunk)
            return nullcontext(pair[name])

        for index in range(start, stop):
            history, chunk, steps = fuzz.generate(seed, index)
            try:
                error = compare_steps(steps, history, (chunk,), bulk=True, open_session=restart)
            except (OSError, EOFError, RuntimeError, ValueError) as exc:
                error = dict(step=len(steps) - 1, differences={type(exc).__name__: str(exc)})
            if error:
                directory = output / str(index)
                # Preserve the actual finding even if it needs a long-lived
                # process to reproduce. Reduce in independent processes.
                fuzz.save(directory / "observed.json", dict(
                    version=fuzz.VERSION, seed=seed, case=index, history=history,
                    chunk=chunk, steps=fuzz.encode(steps), failure=error))
                fuzz.run_case(seed, index, directory)
                raise RuntimeError(f"Mismatch at seed {seed}, case {index}, shard start {start}")
            done = index + 1 - start
            if done == 100 or done % 10000 == 0 or index + 1 == stop:
                samples[done] = {name: resident_kib(p.pid) for name, p in pair.items()}
    return dict(start=start, stop=stop, private_kib=samples)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--jobs", type=int, default=4)
    parser.add_argument("--cases", type=int, default=1_000_000)
    parser.add_argument("--seed", type=int, default=fuzz.DEFAULT_SEED)
    parser.add_argument("--json", type=Path, default=ROOT / "build/endurance.json")
    args = parser.parse_args()
    ranges = partitions(args.cases, args.jobs)
    args.json.parent.mkdir(parents=True, exist_ok=True)
    args.json.unlink(missing_ok=True)
    tasks = [(a, b, args.seed, args.json.parent / "fuzz") for a, b in ranges]
    hashes = {name: sha256(path.read_bytes()).hexdigest() for name, path in ENGINES.items()}
    with ProcessPoolExecutor(max_workers=args.jobs) as workers:
        results = list(workers.map(shard, tasks))
    if [(row["start"], row["stop"]) for row in results] != ranges:
        raise RuntimeError("Incomplete worker reports")
    args.json.write_text(json.dumps(dict(
        reference="libghostty-vt 1.0.0", version=fuzz.VERSION, seed=args.seed,
        sessions=args.cases, binaries=hashes, shards=results), indent=2) + "\n")
    print(f"{args.cases} differential sessions matched in {args.jobs} shards (seed {args.seed})")


if __name__ == "__main__":
    main()
