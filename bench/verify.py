"""Strict differential checks, independent of timing results."""
import argparse
from fixtures import BASELINE, EDGES
from pathlib import Path
import json
import geometry
from probes import ROOT, ENGINES, decode, differences, replies, run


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
    writes = replies(data)
    return dict(replies=len(writes), reply_bytes=sum(map(len, writes)))


def fixtures():
    yield "baseline", BASELINE
    yield "edges", EDGES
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

    yield "queries", {
        "attributes": b"\x1b[c\x1b[>0c\x1b[=c",
        "mode-defaults": b"\x1b[?7$p\x1b[?2027$p\x1b[?999$p\x1b[4$p",
        "mode-updates": b"\x1b[?25l\x1b[?25$p\x1b[?2026h\x1b[?2026$p\x1b[?2026l\x1b[?2026$p",
        "keyboard": b"\x1b[>2u\x1b[=1;2u\x1b[?u\x1b[>8u\x1b[?u\x1b[<u\x1b[?u",
        "screen": b"\x1b[>2u\x1b[?1049h\x1b[?1049$p\x1b[?u\x1b[?1049l\x1b[?u",
        "margins": b"\x1b[3;18r\x1bP$qr\x1b\\\x1b[5 q\x1bP$q q\x1b\\",
        "sgr": b"\x1b[1;2;3;4:4;5;7;8;9;53;32;101m\x1bP$qm\x1b\\",
        "colors": b"\x1b[38;5;99;48;2;1;2;3m\x1bP$qm\x1b\\",
        "capabilities": b"\x1bP+q5463;524742;436f;536d756c78;7537;636C656172;637570;736D756C\x1b\\",
        "unknown": b"\x1bP$qx\x1b\\\x1bP+q3030\x1b\\",
        "padded-bel": b"\x1b]7501; ? \x07\x1b]7501;?\x07",
        "nowrap-wide": b"\x1b[?7l" + b"x" * 96 + "界".encode(),
    }
    yield "late_width", {
        f"{i}-{offset}": b"a" * offset + cluster.encode() + b"\x1b[6n"
        for i, cluster in enumerate(["❤️", "✈️", "⌚︎", "👋🏿", "👨‍👩‍👧", "🧑🏽‍🚀", "🇹🇼", "🇨🇦🇺",
                                     "क्‍ष", "각", "1️⃣", "é", "\u200b", "\u00ad", "\u200d",
                                     "\ufe0f", "\u20e3", "\u0301", "👩🏻‍💻", "🏳️‍🌈"])
        for offset in (0, 94, 95, 96)
    }
    yield "control_transitions", {
        "newline": b"abc\x1b[20h\nZ\x1b[20l\nQ",
        "insert": b"hello\x1b[2G\x1b[4hABC\x1b[4l!",
        "insert-wide": "hello\x1b[2G\x1b[4h界\x1b[4l!".encode(),
        "back-tab": b"abc\x1b[2I!\x1b[Z?",
        "set-tab": b"\x1b[3g\x1b[4G\x1bH\r\t!",
        "clear-tab": b"\t\x1b[g\r\t!",
        "reverse": b"x" * 97 + b"\x1b[?45h\x1b[2D!",
        "extended": b"\x1b[?1045h\x08!",
        "saved": b"\x1b[?1;25s\x1b[?1h\x1b[?25l\x1b[?1;25r\x1b[?1$p\x1b[?25$p",
        "visibility": b"\x1b[?2033h\x1b[?2033h\x1b[?2033l",
        "fresh-prompt": b"old\x1b]133;A\x07$ \x1b]133;B\x07ls\r\n\x1b]133;C\x07out\x1b]133;D;0\x07",
        "links": b"\x1b]8;id=1;https://example.org\x1b\\click\x1b]8;;\x07!",
    }
    yield "input_modes", dict(input_modes())
    yield "kitty_transitions", dict(kitty_transitions())
    yield "unicode17", {
        f"{ord(cp):X}-{offset}": b"a" * offset + cp.encode() + b"\x1b[6n"
        for cp in "\U0001faea\U0001faef\U0001f6d8\U000323b0\U00033479\U00018d80"
        for offset in (0, 94, 95, 96)
    }
    yield "mixed", mixed_streams()
    lines = b"\r\n".join(f"row {i:02d}".encode() for i in range(1, 27))
    yield "lines", {
        f"{area}-{row}-{op}": lines + margins + f"\x1b[{row};4H\x1b[44m\x1b{op}".encode()
        for area, margins in [("full", b""), ("partial", b"\x1b[3;8r")]
        for row in (1, 3, 5, 8, 26)
        for op in ("M", "[L", "[2M", "[99L", "[99M", "[S", "[2T", "[99S", "[99T")
    }
    yield "cursor", {
        f"{row}-{op}": f"\x1b[3;8r\x1b[{row};4H\x1b[{op}X\x1b[6n".encode()
        for row in (1, 3, 5, 8, 26)
        for op in ("99A", "99B", "2E", "2F", "2a", "6\x60", "3e")
    }
    yield "origin", {
        name: b"\x1b[3;8r\x1b[?6h" + data + b"\x1b[?6$p\x1b[6n\x1b[?6n\x1bP$qr\x1b\\"
        for name, data in {
            "home": b"", "absolute": b"\x1b[2;7H", "clamp": b"\x1b[99;99f",
            "vertical": b"\x1b[7G\x1b[99d", "reset": b"\x1b[?6l",
            "region": b"\x1b[4;9r", "save": b"\x1b[2;3H\x1b7\x1b[?6l\x1b8",
            "restore": b"\x1b[1;31mA\x1b[s\x1b[0m\r\x1b[uB",
            "alternate": b"\x1b[?1049h", "return": b"\x1b[?1049h\x1b[4;9r\x1b[?6l\x1b[?1049l",
        }.items()
    }
    yield "wide_runs", {
        f"{start}-{name}": b"A" * start + text.encode()
        for start in (0, 1, 31, 91, 94, 95, 96)
        for name, text in {
            "scripts": "中文測試，かな한글。",
            "mark": "界語言€風\u0301\x1b[6n",
            "style": "語漢\x1b[34m表情🤖\x1b[0m字",
        }.items()
    }
    yield "graphemes", {
        name: text.encode() for name, text in {
            "jamo": "각", "final": "각ᆨ", "conjunct": "क्ष", "linker-zwj": "क्\u200dष",
            "regional": "🇫🇷🇺", "modifier": "👨🏻‍🚀", "heart": "❤︎", "keycap": "1️⃣",
            "prepend": "\u0600界", "thai": "กำ", "tags": "🏴\U000e0067\U000e007f",
            "emoji-zwj": "👩🏾\u200d💻", "unlinked": "a\u200d🙂", "latin": "क्A",
            "syllable": "ᄀ가", "accent": "a\u0301", "unsupported-selector": "🥴\ufe0e",
            "orphan": "\u0301a", "narrow": "☕︎", "disabled": "\x1b[?2027l👨‍💻",
        }.items()
    }
    yield "prepend", {
        f"{i}-{len(prefix)}": (prefix + base + "\x1b[6n").encode()
        for prefix in ["\u0600", "\u0600\u06dd"]
        for i, base in enumerate([" ", "A", "é", "ÿ", "Ā", "界", "🙂", "A\u0301", "\x1b[?7lA"])
    }
    yield "scrollback", {
        str(rows): b"".join(f"row {i:04d}\r\n".encode() for i in range(rows))
        for rows in [1025, 1026, 1503, 1504, 2048]
    }
    yield "events", {
        "directory": b"\x1b]7;file:///tmp/work\x07",
        "progress": b"\x1b]9;4;1;50\x07\x1b]9;4;0\x07",
        "synchronized": b"\x1b[?2026hA\x07\x1b[5n\x1b[?2026l",
    }


def input_modes():
    for n in (1, 9, 40, 47, 66, 67, 1000, 1002, 1003, 1004, 1005, 1006, 1007,
              1015, 1016, 1035, 1036, 1039, 1047, 1048, 1049, 2004):
        mode = f"\x1b[?{n}".encode()
        query = mode + b"$p"
        yield str(n), query + mode + b"h" + query + mode + b"l" + query
    yield "synchronized-reset", b"\x1b[?2026l\x1b[?2026h\x1b[?2026h\x1bc"
    yield "keypad", b"\x1b=\x1b[?66$p\x1b>\x1b[?66$p"
    yield "save", b"start\x1b[?1048htext\x1b[?1048l!"
    for n in (47, 1047, 1049):
        enter, leave = (f"\x1b[?{n}{op}".encode() for op in "hl")
        yield f"switch-{n}", b"abc" + enter + b"Z" + leave + b"!" + enter + b"\x1b[6n"


def kitty_transitions():
    """Observe the flag stack before and after screen and mode transitions."""
    report = b"\x1b[?u"
    for n in (47, 1047, 1049):
        enter, leave = (f"\x1b[?{n}{op}".encode() for op in "hl")
        for flags in range(32):
            push = f"\x1b[>{flags}u".encode()
            for mask in (1, 2, 4, 8, 16):
                for operation in (1, 2, 3):
                    update = f"\x1b[={mask};{operation}u".encode()
                    yield f"{n}-{flags}-{mask}-{operation}", (
                        push + update + report + enter + report + push + report
                        + leave + report + b"\x1b[<u" + report + enter + report
                    )
            yield f"overflow-{n}-{flags}", enter + (push + report) * 9 + b"\x1b[<8u" + report + leave


def mixed_streams():
    """Generate distinct lines and redraws, retaining more than one screen of history."""
    import random
    rng = random.Random(7501)
    samples = {}
    for i in range(16):
        data = bytearray()
        for _ in range(64):
            for _ in range(rng.randrange(1, 5)):
                data.extend(rng.choice([b"", b"\x1b[0m", b"\x1b[31m", b"\x1b[1m",
                                        b"\x1b[38;2;99;20;10m", b"\r\x1b[2K"]))
                data.extend(rng.choices(range(32, 127), k=rng.randrange(1, 118)))
                data.extend(rng.choice([b"", "文".encode(), "e\u0301".encode(), b"\x1b[6n"]))
            data.extend(b"\r\n")
        samples[str(i)] = bytes(data)
    return samples


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--editor", action="store_true", help="include a fresh Neovim recording")
    parser.add_argument("--strict", action="store_true", help="require exact comparison (now the default)")
    parser.add_argument("--json", type=Path)
    args = parser.parse_args()
    groups = dict(fixtures())
    for group, (source, _, _) in geometry.GROUPS.items():
        groups[group] = dict(source())
    if args.editor:
        from nvim_capture import capture
        groups["neovim"] = capture()
    report = {}
    for group, cases in groups.items():
        missed = {}
        for name, data in cases.items():
            diff = geometry.compare(group, data) if group in geometry.GROUPS else compare(data)
            if diff:
                missed[name] = diff
                print(group, name, diff)
        report[group] = dict(total=len(cases), matched=len(cases) - len(missed), differences=missed)
        print(group, len(cases) - len(missed), "/", len(cases))

    if args.json:
        args.json.parent.mkdir(parents=True, exist_ok=True)
        args.json.write_text(json.dumps(report, indent=2) + "\n")
    baseline = json.loads(Path(__file__).with_name("compatibility.json").read_text())
    if not args.editor:
        del baseline["neovim"]
    if report.keys() != baseline.keys():
        raise SystemExit("Compatibility groups changed")
    for group, result in report.items():
        if not result["total"] or baseline[group]["total"] != result["total"]:
            raise SystemExit(f"{group} case count changed")
        if result["differences"]:
            raise SystemExit(f"Compatibility difference in {group}")
    print(sum(r["matched"] for r in report.values()), "exact matches")


if __name__ == "__main__":
    main()
