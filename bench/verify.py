"""Strict differential checks, independent of timing results."""
import argparse
import importlib.util
from pathlib import Path
import json
from probes import ROOT, ENGINES, decode, differences, run


def compare(data, chunks=(1, 7, 16384)):
    frames = {}
    for engine in ENGINES:
        outputs = [run(engine, data, chunk)[1] for chunk in chunks]
        if len(set(outputs)) != 1:
            raise RuntimeError(f"{engine} changed with chunk size")
        frames[engine] = decode(outputs[0])
    diff = differences(frames["ratty"], frames["ghostty"])
    if "events" in diff:
        diff["events"] = {name: trace_info(frame["events"]) for name, frame in frames.items()}
    return diff


def trace_info(data):
    """Count PTY bytes separately from the probe protocol's event framing."""
    pos = 0
    count = size = 0
    while pos < len(data):
        tag = data[pos:pos + 1]
        pos += 1
        fields = {b"B": 0, b"P": 1, b"T": 1, b"C": 1, b"S": 6}[tag]
        for i in range(fields):
            if tag == b"S" and i == 2:
                pos += 1  # One byte of progress separates kind and ID.
            n = int.from_bytes(data[pos:pos + 4], "little")
            pos += 4 + n
            if tag == b"P":
                count += 1
                size += n
    if pos != len(data):
        raise ValueError("Invalid event record")
    return dict(replies=count, reply_bytes=size)


def fixtures():
    spec = importlib.util.spec_from_file_location("edge", ROOT / "experiments/replay.py")
    edge = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(edge)
    yield "duvy", edge.compare.examples()
    yield "edges", edge.CASES
    sequence = [
        b"abc\x1b[6n\x07", b"\x1b]2;first\x07\x1b[5n", b"\x1b[?1049h",
        b"\x1b[1;31mALT\x1b[6n", b"\x1b[?1049l", b"\r" + b"x" * 96,
        b"\x1b[0m", b"Y\x1b[6n", b"\x1b[?25l", b"\x1b[?25h",
    ]
    yield "prefixes", {str(i): b"".join(sequence[:i]) for i in range(1, len(sequence) + 1)}
    yield "toggle", {"resume-wrap": b"\x1b[?7l" + b"x" * 96 + b"\x1b[?7h!"}
    cases = json.loads((ROOT.parent / "osc7501/tests/fixtures/parse.json").read_text())["cases"]
    yield "osc", {c["name"]: b"\x1b]7501;" + c["body"].encode() + b"\x1b\\"
                  for c in cases if c.get("direction") != "reply"}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--editor", action="store_true", help="include a fresh Neovim recording")
    parser.add_argument("--strict", action="store_true", help="fail on any difference, including known gaps")
    parser.add_argument("--json", type=Path)
    args = parser.parse_args()
    groups = dict(fixtures())
    if args.editor:
        from nvim_capture import capture
        groups["neovim"] = capture()
    report = {}
    for group, cases in groups.items():
        missed = {}
        for name, data in cases.items():
            diff = compare(data)
            if diff:
                missed[name] = diff
                print(group, name, diff)
        report[group] = dict(total=len(cases), matched=len(cases) - len(missed), differences=missed)
        print(group, len(cases) - len(missed), "/", len(cases))

    if args.json:
        args.json.parent.mkdir(parents=True, exist_ok=True)
        args.json.write_text(json.dumps(report, indent=2) + "\n")
    baseline = json.loads(Path(__file__).with_name("compatibility.json").read_text())
    for group, result in report.items():
        expected = baseline[group]
        if expected["total"] != result["total"]:
            raise SystemExit(f"{group} case count changed")
        for name, diff in result["differences"].items():
            if args.strict or diff != expected["differences"].get(name):
                raise SystemExit(f"Compatibility difference in {group}/{name}")
    if any(r["differences"] for r in report.values()):
        print("Known differences remain. Use --strict to require an exact match.")


if __name__ == "__main__":
    main()
