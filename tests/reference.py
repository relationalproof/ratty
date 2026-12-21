"""Compare Ratty against the optional sibling libghostty-vt probe."""
import importlib.util
from replay import ROOT, decode, run

spec = importlib.util.spec_from_file_location("edge", ROOT / "experiments/replay.py")
edge = importlib.util.module_from_spec(spec)
spec.loader.exec_module(edge)
compare = edge.compare


def project(data):
    binary = run(data, "--dump", 96, 26)
    if binary != run(data, "--dump", 96, 26, 1):
        raise AssertionError("Ratty changed with single-byte writes")
    (x, y, visible, _, history, status, replies), cells = decode(binary, 96, 26)
    text = [c for c, *_ in cells]
    style = [(fg if c.strip() else 256, bg, int(flags != 0)) for c, fg, bg, flags in cells]
    return dict(text=text, style=style, cursor=(x, y if visible else 255),
                history=history, status=status, replies=replies)


def check(cases, allowed):
    regressions = []
    matched = 0
    for name, data in cases.items():
        ref = compare.view(compare.GHOST, compare.run(compare.GHOST, data))
        actual = project(data)
        diff = [k for k in ref if ref[k] != actual[k]]
        if diff:
            if set(diff) - allowed.get(name, set()):
                regressions.append(name)
            print(name, diff)
            for k in diff:
                if k in ("text", "style"):
                    pos = next(i for i in range(2496) if actual[k][i] != ref[k][i])
                    print(k, pos, repr(ref[k][pos]), repr(actual[k][pos]))
                else:
                    print(k, ref[k], actual[k])
        else:
            matched += 1
    print("Matched", matched, "of", len(cases))

    if regressions:
        raise SystemExit("New differences in " + ", ".join(regressions))


if __name__ == "__main__":
    remaining = {name: {"text", "cursor"} for name in (
        "wide-edge", "alternate", "cjk", "combining", "emoji", "region", "nowrap"
    )}
    for name in ("wide-overwrite", "insert", "delete", "erase-chars"):
        remaining[name] = {"text"}
    remaining["engine/left"] = {"text", "style"}
    check(compare.examples(), remaining)
    check(edge.CASES, {"combining": {"text", "cursor"}, "ZWJ": {"text", "cursor"},
                       "alternate": {"text"}})
