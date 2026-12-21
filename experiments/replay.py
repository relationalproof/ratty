"""Replay small inputs through Duvy's two existing 96x26 probes."""
from pathlib import Path
import sys

bench = Path(__file__).resolve().parents[2] / "duvy/rattle/bench"
if not (bench / "compare.py").is_file():
    raise SystemExit(f"Missing Duvy comparison tools in {bench}")
sys.path.insert(0, str(bench))
import compare

EDGE = b"x" * 96
CASES = {
    "CUU": EDGE + b"\x1b[A!",
    "EL": EDGE + b"\x1b[K!",
    "SGR": EDGE + b"\x1b[31m!",
    "combining": "e\u0301X".encode(),
    "ZWJ": "👩\u200d💻X".encode(),
    "DSR": b"hi\x1b[6n",
    "DCS": b"\x1bPabc\x1b\\X",
    "alternate": b"a\x1b[?1049hY",
    "invalid_id": b"\x1b]7501;state=blocked:id=a//b\x07",
}


def inspect(exe, data):
    if not exe.is_file():
        raise SystemExit(f"Build the Duvy probe first: {exe}")
    full = compare.run(exe, data, len(data))
    for chunk in (1, 2, 7, 16, 95):
        # Ignore elapsed time, compare all exported state and reply counts.
        if full[1:] != compare.run(exe, data, chunk)[1:]:
            raise ValueError(f"{exe} changed with chunk={chunk}: {data!r}")
    return compare.view(exe, full)


def summary(view):
    return (f"cursor={view['cursor']} replies={view['replies']}B "
            f"status={view['status']}")


def main():
    print(f"{'case':12} {'Duvy / libghostty-vt':38} {'Duvy / Rattle':38} differences")
    for name, data in CASES.items():
        ref = inspect(compare.GHOST, data)
        proto = inspect(compare.RT, data)
        diff = [key for key in ref if ref[key] != proto[key]]
        print(f"{name:12} {summary(ref):38} {summary(proto):38} {','.join(diff) or '='}")


if __name__ == "__main__":
    main()
