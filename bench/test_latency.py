"""Run with the optional Pango, Cairo, and Neovim dependencies installed."""
from hashlib import sha256
import unittest

from latency import KEYS, measure, streams
from probes import ENGINES, decode, session
from raster import Canvas, rgb


def pixels(canvas):
    return sha256(canvas.surface.get_data()).digest()


class TestFrames(unittest.TestCase):
    def test_incremental_paint_matches_fresh_canvas(self):
        blocks = [b"\x1b[1;3;31;44mHello", b"\x1b[2;5H", "界e\u0301".encode(),
                  b"\x1b[2;6H", b"\x1b[?25l", b"\x1b[?25h", b"\x1b[2;5H.",
                  b"\x1b[1;95H" + "語".encode(), b"\x1b[1;95H", b"\x1b[1;96H", b"\x1b[H", b"\x1b[1;96H",
                  b"\x1b[?25l", b"\x1b[?25h\x1b[0m\x1b[2J", b"\x1b[H\x1b[38;5;123mHello"]
        for name in ENGINES:
            canvas = Canvas()
            previous = None
            cache = {}
            with session(name) as exchange:
                for block in blocks:
                    raw = exchange(block)[2]
                    view = decode(raw, row_cache=cache)
                    self.assertEqual(view, decode(raw))
                    with self.assertRaises(ValueError):
                        decode(raw[:-1], row_cache=cache)
                    canvas.paint(view)
                    fresh = Canvas()
                    fresh.paint(view)
                    self.assertEqual(pixels(canvas), pixels(fresh), (name, block, view["cursor"]))
                    self.assertNotEqual(previous, pixels(canvas))
                    previous = pixels(canvas)

    def test_palette_and_truecolor(self):
        self.assertEqual(rgb(16, 7), (0, 0, 0))
        self.assertEqual(rgb(231, 0), (1, 1, 1))
        self.assertEqual(rgb(232, 0), (8/255,) * 3)
        self.assertEqual(rgb(0x0100ff00, 0), (0, 1, 0))

    def test_replay_and_live_frames(self):
        for name, inputs in [*streams(), ("neovim", KEYS)]:
            sequence = inputs if name == "neovim" else inputs[:4]
            report = measure(sequence, 2, live=name == "neovim")
            for engine in ENGINES:
                self.assertEqual(len(report["samples_ns"][engine]), 2 * (len(sequence) - 1))
                self.assertGreater(report["summary_ns"][engine]["total"]["p50"], 0)


if __name__ == "__main__":
    unittest.main()
