"""Run with the optional Pango, Cairo, and Neovim dependencies installed."""
from hashlib import sha256
import unittest

from latency import KEYS, measure, streams
from probes import ENGINES, decode, session
from paired import focused
from raster import Canvas, rgb


def pixels(canvas):
    return sha256(canvas.surface.get_data()).digest()


class TestFrames(unittest.TestCase):
    def test_focused_pairs_preserve_slots_and_alternate_order(self):
        original = ENGINES.copy()
        report = focused(dict(previous=ENGINES["ratty"], current=ENGINES["ratty"]), 2)
        self.assertEqual(ENGINES, original)
        self.assertEqual([t["first"] for t in report["trials"]], ["previous", "current"])
        self.assertEqual(set(report["change_pct"]), {"height", "static_p50", "static_p95"})
        for trial in report["trials"]:
            for role in ("previous", "current"):
                self.assertEqual(len(trial[role]["height_ns"]), 93)
                self.assertGreater(trial[role]["static_ns"]["p95"], 0)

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
                    canvas.paint(decode(raw, row_cache=cache, grouped=True))
                    fresh = Canvas()
                    fresh.paint(view)
                    self.assertEqual(pixels(canvas), pixels(fresh), (name, block, view["cursor"]))
                    self.assertNotEqual(previous, pixels(canvas))
                    previous = pixels(canvas)

    def test_cached_viewport_preserves_history(self):
        for name in ENGINES:
            cache = {}
            with session(name, history=3) as exchange:
                raw = exchange(b"row\r\n" * 32)[2]
                first = decode(raw, row_cache=cache, grouped=True)
                self.assertGreater(first["history"], 0)
                self.assertEqual(first, decode(raw, grouped=True))
                raw = exchange("行".encode())[2]
                second = decode(raw, row_cache=cache, grouped=True)
                self.assertIs(first["cell_rows"][0], second["cell_rows"][0])
                self.assertIsNot(first["cell_rows"][-1], second["cell_rows"][-1])
                second["cells"] = [cell for row in second.pop("cell_rows") for cell in row]
                self.assertEqual(second, decode(raw))
                with self.assertRaises(ValueError):
                    decode(raw[:-1], row_cache=cache, grouped=True)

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
