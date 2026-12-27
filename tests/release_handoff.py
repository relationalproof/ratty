"""Exchange every fixture version between two trusted ABI 1 builds."""
import argparse
from collections import Counter
from hashlib import sha256
import os
from pathlib import Path
from runpy import run_path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
LIMIT = 1 << 20


def binding(path):
    with patch.dict(os.environ, RATTY_LIBRARY=str(path.resolve())):
        api = run_path(str(ROOT / "bindings/python/ratty.py"))
    if api["ABI_VERSION"] != 1 or api["READER_VERSION"] < 6:
        raise ValueError("Expected ABI 1 with a version 6 reader")
    return api["Terminal"]


def streams():
    yield 1, b"\x1b]2;title\x1b\\\x1b[>31u\x1b[?u\x1b[6n"
    yield 2, b"\x1b_Ga=T,i=9,s=1,v=1,C=1;YWJj/w==\x1b\\"
    yield 3, b"\x1bPq#1;2;0;100;0~\x1b\\\x1bPq#1!2~\x1b\\"
    yield 4, b"\x95\x8c\x1b_Ga=a,i=7,v=4;\x1b\\!"
    yield 5, b"\x95\x8c\x1b_Ga=p,i=7,C=1;\x1b\\\x1b_Ga=d,d=i,i=7;\x1b\\"
    yield 6, "\x1b[2b界e\u0301\x1b[?1049hALT\x1b[?1049l\x1b[6n".encode()


def feed(term, data):
    if data and term.feed(data) != len(data):
        raise AssertionError("Unexpected event queue pressure")


def observe(term):
    # Serialize before draining to include pending events in the comparison.
    return (term.snapshot(LIMIT), term.state(), term.text(), term.events(),
            term.key(78), term.paste(b"one\ntwo"), term.focus(True))


def compare(sender, receiver, version, data, split):
    image = (ROOT / f"tests/fixtures/terminal-v{version}.bin").read_bytes()
    with sender.restore(image) as live:
        if live.state().snapshot_version != version or live.snapshot(LIMIT) != image:
            raise AssertionError(("fixture", version))
        feed(live, data[:split])
        saved = live.snapshot(LIMIT)
        with receiver.restore(saved) as resumed:
            if resumed.snapshot(LIMIT) != saved:
                raise AssertionError(("midstream", version, split))
            for term in (live, resumed):
                feed(term, data[split:])
            if observe(live) != observe(resumed):
                raise AssertionError(("continuation", version, split))
            for cols, rows in [(7, 3), (16, 5), (8, 2)]:
                for term in (live, resumed):
                    term.resize(cols, rows)
                    feed(term, b"\r\nnext\x1b[6n")
                if observe(live) != observe(resumed):
                    raise AssertionError(("resize", version, split, cols, rows))
            if 2 <= version <= 5:
                for ms in (0, 1, 20, 40, 75):
                    if live.tick(ms) != resumed.tick(ms) or live.paint(128, 80) != resumed.paint(128, 80):
                        raise AssertionError(("pixels", version, split, ms))
                    if live.snapshot(LIMIT) != resumed.snapshot(LIMIT):
                        raise AssertionError(("animation state", version, split, ms))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("previous", type=Path)
    parser.add_argument("current", type=Path)
    args = parser.parse_args()
    digests = [sha256(path.read_bytes()).hexdigest() for path in (args.previous, args.current)]
    if digests[0] == digests[1]:
        parser.error("Use two distinct libraries")
    print("ABI 1 SHA-256", *digests)
    old, new = binding(args.previous), binding(args.current)
    counts = Counter()
    for sender, receiver in ((old, new), (new, old)):
        for version, data in streams():
            for split in range(len(data) + 1):
                compare(sender, receiver, version, data, split)
                counts[version] += 1
    print(sum(counts.values()), "bidirectional release handoffs matched", dict(counts))


if __name__ == "__main__":
    main()
