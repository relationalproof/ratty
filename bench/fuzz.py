"""Generate and reduce reproducible differential sessions for the VT probes."""
import argparse
import codecs
import json
from pathlib import Path
from random import Random
import re

from geometry import HostInput, compare_steps
from input_check import key, mouse
from probes import ROOT, validate_geometry

VERSION = 1
DEFAULT_SEED = 7501
DEFAULT_CASES = 4096


def generate(seed, index):
    """Address any case directly without replaying earlier random choices."""
    rng = Random(f"ratty-{VERSION}-{seed}-{index}")
    choose = rng.choice
    history = choose([0, 1, 1000])
    chunk = choose([1, 2, 7, 64, 16384])
    cols, rows = rng.randint(5, 32), rng.randint(3, 10)
    steps = [(cols, rows)]

    def line():
        alphabet = ["a", "z", " ", "0", "文", "👩🏾‍💻", "e\u0301", "🙂"]
        return "".join(choose(alphabet) for _ in range(rng.randint(1, cols + 3))).encode()

    def position():
        return f"\x1b[{rng.randint(1, rows)};{rng.randint(1, cols)}H".encode()

    def style():
        code = choose(["0", "1;3", "4:3", "32;44", f"38;5;{rng.randrange(256)}"])
        return f"\x1b[{code}m".encode()

    def size():
        return rng.randint(3, 36), rng.randint(2, 12), rng.randint(6, 14), rng.randint(12, 24)

    profile = index % 4
    if profile == 0:
        steps += [b"\r\n".join(line() for _ in range(rng.randint(1, rows + 2))),
                  size(), b"\x1b[6n", (cols, rows)]
    elif profile == 1:
        for _ in range(rng.randint(4, 12)):
            edit = choose([b"\x1b[K", b"\x1b[2K", b"\x1b[2P", b"\x1b[2@", b"\x1b[3X"])
            steps.append(choose([line(), position(), style(), edit, b"\r\n", b"\x1b[6n"]))
    elif profile == 2:
        # Leave a parser token open across a resize, then query the new geometry.
        token = choose([line(), style(), position(), b"\x1b]2;ratty\x07", b"\x1b[?7$p", "界".encode()])
        cut = rng.randrange(1, len(token)) if len(token) > 1 else 1
        steps += [b"\x1b[?2048h" + token[:cut], size(), token[cut:] + b"\x1b[18t",
                  b"\x1b[?2048l", line(), b"\x1b[6n"]
    else:
        steps += [position(), style() + line(), b"\x1b[?1049h\x1b[H"]
        for _ in range(rng.randint(2, 7)):
            steps.append(choose([line(), style(), b"\x1b[?u", b"\x1b[?1049$p",
                                 b"\x1b]7501;?\x07", b"\x1b[5n\x07", b"\x1b[6n"]))
        steps += [b"\x1b[?1049l", b"\x1b[6n"]
    return history, chunk, steps


def interactive(seed, index):
    """Interleave negotiated input with the original VT operations."""
    history, chunk, ops = generate(seed, index)
    rng = Random(f"interactive-2-{seed}-{index}")
    pick = rng.choice
    cols, rows = ops[0]
    tracking = pick([9, 1000, 1002, 1003])
    fmt = pick([1005, 1006, 1015, 1016])
    mode = f"\x1b[?1;1004;2004;{tracking};{fmt}".encode()
    flags = rng.randrange(32)
    start = mode + b"h" + f"\x1b[>{flags}u".encode()
    stop = b"\x1b[<u" + mode + b"l"
    events = [key(pick([75, 76, 77, 78]), rng.randrange(8), action=rng.randrange(3)),
              key(20, pick([0, 1, 2, 4]), "a", 97),
              b"F\x01", b"F\x00", b"P" + pick([b"one\ntwo", b"\x1b[201~", "文".encode()])]
    rng.shuffle(events)
    x, y = rng.randrange(cols * 10), rng.randrange(rows * 21)
    steps = [ops[0], start, HostInput(events.pop()), ops[1], HostInput(events.pop())]
    steps += [HostInput(mouse(action, 1, x + action, y, held=action != 1))
              for action in [0, 2, 2, 1]]
    for op in ops[2:]:
        steps.append(op)
        if events:
            steps.append(HostInput(events.pop()))
    steps.extend(HostInput(event) for event in events)
    steps += [stop, HostInput(key(78)), HostInput(b"F\x00"), HostInput(b"Ptail\n")]
    return history, chunk, steps


def compare(history, chunk, steps):
    try:
        return compare_steps(steps, history, (chunk,), bulk=True,
                             restore=any(isinstance(op, HostInput) for op in steps))
    except (EOFError, BrokenPipeError, TimeoutError, RuntimeError, ValueError) as exc:
        # A probe failure must retain the full input even without a decoded frame.
        return dict(step=len(steps) - 1, differences={type(exc).__name__: str(exc)})


def reduce_sequence(items, reproduces):
    """Delete progressively smaller spans, preserving order and nonempty inputs."""
    parts = 2
    while len(items) > 1:
        width = (len(items) + parts - 1) // parts
        for start in range(0, len(items), width):
            candidate = items[:start] + items[start + width:]
            if reproduces(candidate):
                items = candidate
                parts = max(2, parts - 1)
                break
        else:
            if parts >= len(items):
                break
            parts = min(len(items), parts * 2)
    return items


def minimize(steps, failure, check, budget=512):
    """Keep the same differing fields while reducing operations and write bytes."""
    signature = set(failure["differences"])
    remaining = budget
    steps = steps[:failure["step"] + 1]
    stream = b"".join(op for op in steps if isinstance(op, bytes))
    complete = codecs.utf_8_decode(stream)[1] == len(stream)

    def matches(candidate):
        nonlocal remaining
        if remaining == 0:
            return False
        # A reduction may end at a split scalar, but it must not introduce
        # invalid UTF-8 and accidentally reproduce an unrelated decoder issue.
        try:
            codecs.utf_8_decode(b"".join(op for op in candidate if isinstance(op, bytes)), "strict", complete)
        except UnicodeDecodeError:
            return False
        remaining -= 1
        return set(check(candidate).get("differences", {})) == signature

    steps = reduce_sequence(steps, matches)
    for i, op in enumerate(steps):
        if isinstance(op, bytes):
            # Delete whole scalars first. Boundary fragments stay in their
            # original writes so a resize can still split a multibyte scalar.
            units = re.findall(rb"[\x80-\xbf]+|[^\x80-\xbf][\x80-\xbf]*", op)
            reduced = reduce_sequence(units, lambda part: matches(steps[:i] + [b"".join(part)] + steps[i + 1:]))
            steps[i] = b"".join(reduced)
    return reduce_sequence(steps, matches)


def encode(steps):
    return [{"input": op.data.hex()} if isinstance(op, HostInput) else
            {"write": op.hex()} if isinstance(op, bytes) else {"resize": list(op)} for op in steps]


def host_event(data):
    if not 1 <= len(data) <= 4096:
        raise ValueError("Invalid event length")
    if data[:1] == b"P" or data in (b"F\x00", b"F\x01"):
        return HostInput(data)
    if (data[:1] == b"M" and len(data) == 13 and data[1] <= 2
            and data[2] <= 11 and data[3] <= 63 and data[4] <= 1):
        return HostInput(data)
    if (data[:1] == b"K" and len(data) >= 10 and data[1] < 176 and data[2] <= 2
            and max(data[3:5]) <= 63 and data[5] <= 1):
        chr(int.from_bytes(data[6:10], "little")).encode()
        data[10:].decode()
        return HostInput(data)
    raise ValueError("Invalid host event")


def decode(record):
    history, chunk = record["history"], record["chunk"]
    if record["version"] not in (VERSION, 2) or not 1 <= len(record["steps"]) <= 128:
        raise ValueError("Unsupported replay version or step count")
    if type(history) is not int or type(chunk) is not int or not 0 <= history <= 1000 or not 1 <= chunk <= 65536:
        raise ValueError("Invalid replay limits")
    steps = []
    for op in record["steps"]:
        if op.keys() == {"write"}:
            data = bytes.fromhex(op["write"])
            if not 1 <= len(data) <= 65536:
                raise ValueError("Invalid replay write length")
            steps.append(data)
        elif op.keys() == {"input"} and record["version"] == 2:
            steps.append(host_event(bytes.fromhex(op["input"])))
        elif op.keys() == {"resize"}:
            validate_geometry(op["resize"], history)
            steps.append(tuple(op["resize"]))
        else:
            raise ValueError("Invalid replay operation")
    return history, chunk, steps


def save(path, record):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(record, indent=2) + "\n")


def run_case(seed, index, output, oracle=compare, version=VERSION):
    history, chunk, steps = (interactive if version == 2 else generate)(seed, index)

    def check(ops):
        return oracle(history, chunk, ops)

    failure = check(steps)
    if not failure:
        return True
    base = dict(version=version, seed=seed, case=index, history=history, chunk=chunk)
    save(output / "original.json", dict(base, steps=encode(steps), failure=failure))
    reduced = minimize(steps, failure, check)
    result = check(reduced)
    if result.get("differences", {}).keys() != failure["differences"].keys():
        raise RuntimeError("Unstable failure during reduction")
    path = output / "minimized.json"
    save(path, dict(base, steps=encode(reduced), failure=result))
    print(f"Mismatch at seed {seed}, case {index} {failure}")
    print(f"python3 -B bench/fuzz.py --replay {path}")
    return False


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ROOT / "build/fuzz")
    parser.add_argument("--interactive", action="store_true", help="generate version 2 host input sessions")
    parser.add_argument("--seed", type=int, default=DEFAULT_SEED)
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--cases", type=int, default=DEFAULT_CASES)
    group.add_argument("--case", type=int)
    group.add_argument("--replay", type=Path)
    args = parser.parse_args()
    if args.replay:
        result = compare(*decode(json.loads(args.replay.read_text())))
        print(result or "Replay matched")
        return int(bool(result))
    if args.cases < 1 or (args.case is not None and args.case < 0):
        parser.error("Expected a positive case count or a nonnegative case index")
    indices = range(args.cases) if args.case is None else [args.case]
    version = 2 if args.interactive else VERSION
    for index in indices:
        if not run_case(args.seed, index, args.output, version=version):
            return 1
    print(f"{len(indices)} differential sessions matched (v{version}, seed {args.seed})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
