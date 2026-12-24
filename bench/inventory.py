"""Inventory public C entry points and exercise every declared VT mode."""
import json
from pathlib import Path
import re
import subprocess

from probes import ROOT, decode, replies, session

INCLUDE = ROOT / "build/public/install/include/ghostty"
BASELINE = Path(__file__).with_name("inventory.json")


def strip_comments(source):
    return re.sub(r"/\*.*?\*/|//[^\n]*", "", source, flags=re.S)


def symbols():
    """Count external declarations once per header, excluding inline helpers."""
    result = {}
    for path in sorted((INCLUDE / "vt").rglob("*.h")):
        source = strip_comments(path.read_text())
        names = re.findall(r"\bGHOSTTY_API\s+[^;{}()]*?\b(ghostty_\w+)\s*\(", source)
        if names:
            result[str(path.relative_to(INCLUDE))] = sorted(set(names))
    return result


def modes():
    source = (INCLUDE / "vt/modes.h").read_text()
    pattern = r"#define GHOSTTY_MODE_(\w+)\s+\(ghostty_mode_new\((\d+), (true|false)\)\)"
    items = re.findall(pattern, source)
    if not items or len(items) != source.count("#define GHOSTTY_MODE_"):
        raise ValueError("Unparsed mode declarations")
    for name, number, ansi in items:
        yield name, ("" if ansi == "true" else "?") + number


def check_mode(code):
    base = b"\x1b[" + code.encode()
    query = base + b"$p"
    commands = [b"", base + b"h"]
    if code.startswith("?"):
        commands += [base + b"s", base + b"l", base + b"r"]
    else:
        commands += [base + b"l"]
    commands += [b"\x1bc"]
    reports = []
    with session("ratty") as a, session("ghostty") as b:
        for step, command in enumerate(commands):
            actual, expected = a(command + query)[2], b(command + query)[2]
            if actual != expected:
                raise AssertionError((code, step, command, decode(actual)["events"], decode(expected)["events"]))
            reply = replies(decode(actual)["events"])[-1]
            if not reply.startswith(base + b";") or not reply.endswith(b"$y"):
                raise AssertionError((code, reply))
            reports.append(int(reply[-3:-2]))
    return reports


def references(path, names):
    source = strip_comments((ROOT / "bench/ghost" / path).read_text())
    calls = set(re.findall(r"\b(ghostty_\w+)\s*\(", source))
    return sorted(calls & names)


def check_logging():
    result = subprocess.run([ROOT / "build/public/ghost_log"], check=True, capture_output=True)
    if result.stdout or result.stderr != b"[warning](vt): ab\x00cd\n[info]: ab\n":
        raise AssertionError((result.stdout, result.stderr))


def inventory():
    declarations = symbols()
    names = set().union(*declarations.values())
    check_logging()
    adapter = references("adapter.c", names)
    log = references("log.c", names)
    wasm = references("wasm.mjs", names)
    covered = set(adapter) | set(log) | set(wasm)
    results = {name: dict(code=code, reports=check_mode(code)) for name, code in modes()}
    return dict(reference="libghostty-vt 1.0.0", external_functions=len(names),
                adapter_references=adapter, log_references=log, wasm_references=wasm,
                unique_references=len(covered), unreferenced=sorted(names - covered),
                headers=declarations, modes=results)


if __name__ == "__main__":
    data = inventory()
    (ROOT / "build/inventory.json").write_text(json.dumps(data, indent=2) + "\n")
    print(data["unique_references"], "distinct references out of", data["external_functions"],
          "public functions,", len(data["modes"]), "mode traces matched")
    if data != json.loads(BASELINE.read_text()):
        raise SystemExit("Public inventory or mode traces changed")
