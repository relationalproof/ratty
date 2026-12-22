"""Compare the Rattle CLI dump with the public libghostty-vt probe."""
import sys
from replay import ROOT, decode, run

sys.path.insert(0, str(ROOT / "bench"))
import probes
from fixtures import BASELINE, EDGES


def reference(data):
    state = probes.decode(probes.run("ghostty", data)[1])
    status = replies = 0
    for tag, fields in probes.events(state["events"]):
        if tag == b"P":
            replies += len(fields[0])
        elif tag == b"C":
            status = 0
        elif tag == b"S":
            status = [b"idle", b"working", b"blocked", b"done", b"error"].index(fields[0])
    cells = [(text or (" " if width == 0 else ""), fg, bg, flags)
             for text, width, fg, bg, _, flags, _ in state["cells"]]
    return dict(header=(*state["cursor"], state["pending"], state["history"], status, replies),
                cells=cells)


def project(data):
    binary = run(data, "--dump", 96, 26)
    if binary != run(data, "--dump", 96, 26, 1):
        raise AssertionError("Ratty changed with single-byte writes")
    header, cells = decode(binary, 96, 26)
    return dict(header=header, cells=cells)


def check(cases):
    regressions = []
    matched = 0
    for name, data in cases.items():
        ref = reference(data)
        actual = project(data)
        diff = [k for k in ref if ref[k] != actual[k]]
        if diff:
            regressions.append(name)
            print(name, diff)
            for k in diff:
                if k == "cells":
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
    check(BASELINE)
    check(EDGES)
