"""Run a single host session against the Python ABI and public Ghostty C operations."""
import os
import sys
import unittest

from input_check import key, mouse
from probes import ROOT, decode, replies, session

sys.path.insert(0, str(ROOT / "bindings/python"))
os.environ["RATTY_LIBRARY"] = str(ROOT / "build/abi/libratty.so.1")
from ratty import Terminal, pty_replies


def screen(term):
    s = term.state()
    grid, wraps = [], []
    for y in [*range(s.rows), *range(-s.history, 0)]:
        for x in range(s.cols):
            c = term.cell(x, y)
            if x == 0:
                wraps.append(c.wrapped)
            grid.append((c.text if c.kind else "", max(0, c.kind - 1), c.fg, c.bg,
                         c.underline_color, c.flags, c.underline))
    n = s.rows * s.cols
    return dict(cursor=(s.x, s.y, s.visible), pending=s.pending_wrap, alternate=s.alternate,
                history=s.history, cells=grid[:n], wraps=wraps[:s.rows], history_cells=grid[n:],
                history_wraps=wraps[s.rows:], events=list(pty_replies(term.events())))


class Substitution(unittest.TestCase):
    def test_handoff(self):
        streams = [
            ("A界e\u0301".encode(), b"\x1b[6n"),
            (b"\x1b[?1049h\x1b[1;32mALT", b"\x1b[?1049l"),
            (b"a\r\nb\r\nc\r\nd\r\ne", b"\r\nf"),
            (b"\x1b[?1;1000;1006;2004h", b"\x1b[?1;1000;1006;2004l"),
            (b"\x1b[2;4r\x1b[?6h", b"\x1b[3;1HX"),
            (b"12345678", b"wrap"),
        ]
        handoffs = 0
        # Resume at every byte, including incomplete scalars and control strings.
        for data, suffix in streams:
            for cut in range(len(data) + 1):
                handoffs += 1
                with self.subTest(data=data, cut=cut), session("ghostty", 8) as peer:
                    peer(b"J", host_input=True)
                    peer((8, 4, 8, 16))
                    with Terminal(8, 4, 8) as source:
                        source.resize(8, 4)
                        if cut:
                            peer(data[:cut])
                            self.assertEqual(source.feed(data[:cut]), cut)
                        image = source.snapshot(65536)
                    tail = peer(b"U", host_input=True)[2]
                    self.assertTrue(data[:cut].endswith(tail))
                    peer(b"W", host_input=True)
                    self.assertEqual(peer(b"U", host_input=True)[2], tail)
                    with Terminal.restore(image) as t:
                        for step in [data[cut:] + b"\x1b[6n", suffix, (12, 5, 8, 16), b"\x1b[6n"]:
                            if isinstance(step, tuple):
                                t.resize(*step)
                            else:
                                self.assertEqual(t.feed(step), len(step))
                            s = t.state()
                            ref = decode(peer(step)[2], cols=s.cols, rows=s.rows)
                            ref["events"] = replies(ref["events"])
                            self.assertEqual(screen(t), ref)
                            for request, actual in [(key(78), t.key(78)),
                                                    (mouse(0, 1, 8, 16, held=True), t.mouse(0, 1, 0, True, 8, 16))]:
                                self.assertEqual(peer(request, host_input=True)[2], actual)


        print(handoffs, "ABI handoffs matched", 4 * handoffs, "terminal steps")

if __name__ == "__main__":
    unittest.main()
