"""Replay named feature traces against the two persistent native probes."""
import argparse
from dataclasses import dataclass
from hashlib import sha256
import json
from pathlib import Path
import re

from input_check import key, mouse
from probes import ROOT, session
from test_graphics import image, packet

CHUNKS = (1, 7, 16384)
BASELINE = Path(__file__).with_suffix(".json")
SEPARATE = {"Live PTY": "bench/test_tui.py", "Sixel": "bench/test_sixel.py"}


@dataclass(frozen=True)
class Host:
    request: bytes


def cases():
    yield "Legacy keyboard", "control-letter", [Host(key(20, 2, "a", 97))]
    yield "Legacy keyboard", "committed-text", [Host(key(0, text="入力"))]
    yield "VT keyboard modes", "application-cursor", [Host(key(78)), b"\x1b[?1h", Host(key(78))]
    yield "VT keyboard modes", "application-keypad", [b"\x1b[?1035l\x1b=", Host(key(81)), b"\x1b>", Host(key(81))]
    yield "Kitty keyboard", "repeat-release", [
        b"\x1b[>31u", *(Host(key(20, 1, "A", 97, action)) for action in (1, 2, 0))]
    letter = Host(key(20, 0, "a", 97))
    yield "Kitty keyboard", "keyboard-stack", [
        b"\x1b[>1u\x1b[>8u", letter, b"\x1b[<u\x1b[?u", letter]
    press = Host(mouse(0, 1, 12, 47))
    drag = Host(mouse(2, 1, 27, 48, held=True))
    yield "Mouse tracking", "drag", [(20, 6), b"\x1b[?1002h", press, drag, drag, Host(mouse(1, 1, 27, 48))]
    yield "Mouse tracking", "motion-cache", [(20, 6), b"\x1b[?1003h", press, drag, drag, Host(b"m"), drag]
    for mode in (1005, 1006, 1015, 1016):
        distant = Host(mouse(0, 1, 2240, 47))
        yield "Mouse wire format", f"mouse-{mode}", [
            (250, 6), f"\x1b[?1000;{mode}h".encode(), press, distant]
    for suffix in ("h", "l"):
        yield "Alternate scroll", f"scroll-{suffix}", [
            b"\x1b[?1049h", f"\x1b[?1007{suffix}\x1b[?1007$p".encode(), b"\x1b[?1049l"]
    yield "Paste and focus", "paste", [b"\x1b[?2004h", Host(b"Pone\r\ntwo"), Host(b"P\x1b[201~")]
    yield "Paste and focus", "focus", [b"\x1b[?1004h", Host(b"F\1"), Host(b"F\0"), b"\x1bc", Host(b"F\1")]
    yield "Grid, cursor, editing, and SGR", "insert-delete", [
        (8, 3), b"abcde\x1b[2G\x1b[2@xy", b"\x1b[P\x1b[6n"]
    yield "Grid, cursor, editing, and SGR", "styled-erase", [
        b"\x1b[1;38;2;7;8;9;44mcolor", b"\x1b[3G\x1b[K\x1b[0m"]
    for mode in (47, 1047, 1049):
        yield "Screen switching", f"hidden-{mode}", [
            (8, 3), b"x\r\n" * 9, f"\x1b[?{mode}h\x1b[Halt".encode(), (8, 2), (8, 6), (8, 4),
            f"\x1b[?{mode}l\x1b[6n".encode()]
    yield "Resize and history", "wide-reflow", [(8, 3), "abc界xyz".encode() * 6, (5, 4), (12, 3)]
    yield "Resize and history", "history-pull", [(8, 3), b"example\r\n" * 40, (8, 6), (8, 2)]
    yield "Unicode", "emoji-join", ["👩🏾".encode(), "\u200d💻".encode(), b"\x1b[6n"]
    yield "Unicode", "late-selector", [(6, 3), "abcde❤".encode(), "\ufe0f".encode()]
    yield "Device and mode reports", "device", [b"\x1b[c", b"\x1b[>c", b"\x1b[5n\x1b[6n"]
    yield "Device and mode reports", "window", [(11, 5, 8, 16), b"\x1b[14t\x1b[16t\x1b[18t"]
    yield "ANSI and DEC transitions", "insert-mode", [b"word\r\x1b[4hX", b"\x1b[4lY"]
    yield "ANSI and DEC transitions", "origin", [(8, 6), b"\x1b[2;4r\x1b[?6hX", b"\x1b[?6lY"]
    cell = Host(b"L\0\0")
    yield "OSC 8 and OSC 133", "link", [
        b"\x1b]8;id=k;https://example.org\x1b\\go\x1b]8;;\a!", cell, b"\x1b[2J", cell]
    yield "OSC 8 and OSC 133", "prompt", [
        b"\x1b]133;A\a$ ", cell, b"\x1b]133;B\als", Host(b"L\2\0"), b"\r\n\x1b]133;C\aout", Host(b"L\0\1")]
    yield "OSC 52", "clipboard-write", [b"\x1b]52;c;aGk=\a"]
    yield "OSC 52", "clipboard-read", [b"\x1b]52;p;?\x1b", b"\\"]
    text = [(8, 3), "Abc界defg\r\nhello".encode()]
    for rect in (0, 1):
        yield "Text extraction and selection", f"selection-{rect}", [
            *text, Host(bytes([84, 0, 0, 4, 1, rect]))]
    yield "Search", "search-wrap", [*text, Host(b"Sfg")]
    yield "Search", "search-history", [*text, b"\r\nnext" * 5, Host("H界d".encode())]
    yield "Control strings", "split-title", [b"\x1b]2;title\x1b", b"\\"]
    yield "Control strings", "title-to-csi", [b"\x1b]2;title\x1b", b"[2;1HX"]
    yield "Control strings", "request-status", [b"\x1b[31m\x1bP$qm", b"\x1b\\"]
    for name, prefix, suffix in [("scalar", b"ab\xe7", b"\x95\x8c"), ("color", b"\x1b[3", b"1mred")]:
        yield "Session persistence", f"restore-{name}", [prefix, Host(b"V"), suffix, b"\x1b[6n"]
    yield "OSC 5522", "clipboard-transfer", [
        b"\x1b]5522;type=write:id=z\a", b"\x1b]5522;type=wdata:mime=YQ==;YQ==\a", b"\x1b]5522;type=wdata\a"]
    yield "OSC 5522", "clipboard-invalid", [b"\x1b]5522;type=read;!\a"]
    transmit = packet("a=T,i=7,t=d,C=1,s=1,v=1", b"RGBA")
    yield "Kitty graphics", "kitty-placement", [(8, 4, 8, 16), transmit, "image"]
    yield "Kitty graphics", "kitty-before-metrics", [transmit, "image"]
    for name, options in (("columns", "c=2"), ("rows", "r=3"), ("rectangle", "c=2,r=3"),
                          ("offset", "X=12,Y=18"), ("virtual", "U=1,c=2,r=3")):
        data = packet(f"a=T,i=7,s=3,v=2,{options}", b"RGBA" * 6)
        yield "Kitty graphics", f"kitty-deferred-{name}", [
            b"abc", data, "image", (96, 26, 8, 16), "image", b"\x1b[6n"]
    yield "Kitty graphics", "kitty-offset-clamp", [
        (8, 4, 2, 2), packet("a=T,i=7,s=1,v=1,c=2,r=1,X=3,Y=4", b"RGBA"),
        "image", (8, 4, 8, 16), "image", (8, 4, 1, 1), "image"]


def observe(engine, step):
    if isinstance(step, Host):
        return engine(step.request, host_input=True)[2]
    if step == "image":
        result = image(engine, 7)
        if not result:
            raise ValueError("Expected image 7")
        width, height, pixels, placements = result
        return json.dumps([width, height, pixels.hex(), placements]).encode()
    return engine(step)[2]


def replay(feature, name, steps):
    digest = sha256()
    for chunk in CHUNKS:
        with session("ratty", 128, chunk=chunk) as a, session("ghostty", 128, chunk=chunk) as b:
            if feature == "Kitty graphics":
                image(a, 0)
            if feature == "Session persistence":
                b(b"J", host_input=True)
            for i, step in enumerate(steps, 1):
                left, right = observe(a, step), observe(b, step)
                if left != right:
                    raise ValueError(f"{name} differs at step {i}, chunk {chunk}")
                for result in (left, right):
                    digest.update(len(result).to_bytes(4, "little"))
                    digest.update(result)
    return dict(name=name, steps=len(steps), matched=True, sha256=digest.hexdigest())


def check_matrix(features, matrix):
    rows = re.findall(r"^\| ([^|]+) \| (Matched|Partial|Host|Open) \| ([^|]+) \|", matrix, re.M)
    excluded = {name: "host" for name, status, _ in rows if status == "Host"} | SEPARATE
    names = {name for name, _, _ in rows}
    if names != set(features) | set(excluded) or len(features) + len(excluded) != len(rows):
        raise ValueError("Review missing, extra, or duplicate feature rows")
    for name, status, score in rows:
        expected = "Host" if status == "Host" else "Separate"
        if name in features:
            group = features[name]
            expected = f"{sum(t['matched'] for t in group)}/{len(group)}"
        if score != expected:
            raise ValueError(f"{name} should report {expected} in COMPATIBILITY.md")
    return excluded


def report(traces, matrix):
    features = {}
    seen = set()
    for feature, name, steps in traces:
        if not steps or name in seen:
            raise ValueError(f"Empty or duplicate trace {name}")
        seen.add(name)
        features.setdefault(feature, []).append(replay(feature, name, steps))
    excluded = check_matrix(features, matrix)
    return dict(reference="libghostty-vt 1.0.0", chunks=list(CHUNKS), excluded=excluded,
                feature_count=len(features), traces=len(seen),
                checkpoints=sum(t["steps"] for group in features.values() for t in group) * len(CHUNKS),
                matched=sum(t["matched"] for group in features.values() for t in group),
                features=features)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--case", choices=[name for _, name, _ in cases()])
    parser.add_argument("--json", type=Path, default=ROOT / "build/behavior.json")
    args = parser.parse_args()
    if args.case:
        trace = next(t for t in cases() if t[1] == args.case)
        result = replay(*trace)
        print(json.dumps(result, indent=2))
        if result not in json.loads(BASELINE.read_text())["features"][trace[0]]:
            raise SystemExit("Behavior changed")
        return
    result = report(cases(), (ROOT / "COMPATIBILITY.md").read_text())
    if BASELINE.exists() and args.json.exists() and args.json.samefile(BASELINE):
        parser.error("Write the candidate report to a separate file")
    args.json.parent.mkdir(parents=True, exist_ok=True)
    args.json.write_text(json.dumps(result, indent=2) + "\n")
    print(f"{result['matched']}/{result['traces']} matching traces across {result['feature_count']} features")
    if args.json.read_bytes() != BASELINE.read_bytes():
        raise SystemExit("Behavior changed. Review the generated report against bench/behavior.json.")


if __name__ == "__main__":
    main()
