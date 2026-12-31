"""Run with the optional Pango, Cairo, and Neovim dependencies installed."""
from hashlib import sha256
import unittest

from latency import KEYS, METRICS, measure, streams
from probes import ENGINES, decode, session
from paired import focused, height_transitions
from raster import Canvas, rgb


def pixels(canvas):
    return sha256(canvas.surface.get_data()).digest()


class TestFrames(unittest.TestCase):
    def test_focused_pairs_preserve_slots_and_alternate_order(self):
        original = ENGINES.copy()
        report = focused(dict(previous=ENGINES["ratty"], current=ENGINES["ratty"]), 2)
        self.assertEqual(ENGINES, original)
        self.assertEqual([t["first"] for t in report["trials"]], ["previous", "current"])
        self.assertEqual(set(report["change_pct"]), {"height", "blank", "static_p50", "static_p95"})
        self.assertNotEqual(report["height_sha256"], report["blank_sha256"])
        self.assertEqual([step["after"] for step in report["blank_transitions"]], report["blank_sizes"])
        for trial in report["trials"]:
            for role in ("previous", "current"):
                self.assertEqual(len(trial[role]["height_ns"]), 93)
                self.assertEqual(len(trial[role]["blank_ns"]), 93)
                self.assertGreater(trial[role]["static_ns"]["p95"], 0)

    def test_startup_waits_for_cursor_show_after_a_partial_redraw(self):
        from unittest.mock import patch
        from nvim_capture import read_frame

        ready, quiet = ([1], [], []), ([], [], [])
        with patch("nvim_capture.select.select", side_effect=[ready, quiet, ready, quiet]), \
                patch("nvim_capture.os.read", side_effect=[b"open\x1b[?", b"25h"]):
            self.assertEqual(read_frame(1, ending=b"\x1b[?25h"), b"open\x1b[?25h")
        with patch("nvim_capture.select.select", side_effect=[ready, quiet]), \
                patch("nvim_capture.os.read", return_value=b"open"), \
                patch("nvim_capture.time.monotonic", side_effect=[0, 1, 2, 6]):
            with self.assertRaises(TimeoutError):
                read_frame(1, ending=b"\x1b[?25h")

    def test_live_editor_requires_the_same_bytes_before_timing(self):
        from contextlib import nullcontext
        from unittest.mock import call, patch
        from latency import live_editor, reference_startup

        reference_startup.cache_clear()
        self.addCleanup(reference_startup.cache_clear)
        launches = [nullcontext(pair) for pair in enumerate([b"a", b"b", b"b", b"a", b"b", b"b"])]
        with patch("latency.startup", side_effect=launches) as start, \
                patch("latency.check_variant") as check:
            with live_editor() as live:
                self.assertEqual(live, (4, b"b"))
            with live_editor() as live:
                self.assertEqual(live, (5, b"b"))
            self.assertEqual(start.call_count, 6)
            self.assertEqual(check.call_args_list, [call(b"a", b"b"), call(b"b", b"a")])

    def test_unstable_startup_is_bounded_and_trial_errors_propagate(self):
        from contextlib import nullcontext
        from unittest.mock import patch
        from latency import live_editor, reference_startup

        with patch("latency.startup", side_effect=[nullcontext((0, bytes([i]))) for i in range(3)]), \
                patch("latency.check_variant"):
            with self.assertRaisesRegex(ValueError, "No repeated"):
                reference_startup.__wrapped__()
        with patch("latency.reference_startup", return_value=b"b"), \
                patch("latency.startup", return_value=nullcontext((0, b"a"))) as start, \
                patch("latency.check_variant"):
            with self.assertRaisesRegex(ValueError, "No matching"):
                with live_editor():
                    self.fail("Unexpected trial")
            self.assertEqual(start.call_count, 3)
            start.return_value = nullcontext((1, b"b"))
            with self.assertRaisesRegex(ValueError, "timed update"):
                with live_editor():
                    raise ValueError("timed update")
            self.assertEqual(start.call_count, 4)

    def test_startup_variant_replay_checks_frames_events_and_pixels(self):
        from contextlib import redirect_stderr
        from io import StringIO
        from unittest.mock import patch
        from latency import check_variant

        log = StringIO()
        with redirect_stderr(log):
            check_variant(b"\x1b[H", b"\x1b[1;1H")
            self.assertIn(sha256(b"\x1b[1;1H").hexdigest(), log.getvalue())
            for changed in (b"Y", b"X\a"):
                with self.assertRaisesRegex(ValueError, "terminal frame"):
                    check_variant(b"X", changed)
            with patch("latency.Canvas") as canvas:
                canvas.return_value.surface.get_data.side_effect = [b"a", b"a", b"a", b"b"]
                with self.assertRaisesRegex(ValueError, "pixels"):
                    check_variant(b"\x1b[H", b"\x1b[1;1H")

    def test_capture_mismatch_identifies_stages_and_release_roles(self):
        from contextlib import nullcontext
        from unittest.mock import patch

        roles = dict(ratty="previous", ghostty="current")
        base = (b"a", b"b", b"c")
        for index, stage in enumerate(("input", "frame", "pixels")):
            changed = list(base)
            changed[index] = b"z"
            pair = [([], [base]), ([], [tuple(changed)])]
            with patch("latency.session", return_value=nullcontext()), \
                    patch("latency.trial", side_effect=pair):
                expected = f"previous vs current mismatch in run 1 at update 0 {stage} {base[index].hex()} -> 7a$"
                with self.assertRaisesRegex(ValueError, expected):
                    measure([b"x"], 1, roles=roles)

    def test_previous_decoder_and_renderer_follow_the_previous_binary(self):
        from unittest.mock import Mock, patch
        from version_pair import trial

        baseline = Mock(wraps=decode)
        previous = Mock(wraps=Canvas)
        for swap in (False, True):
            baseline.reset_mock()
            previous.reset_mock()
            height = {field: {name: 0 for name in ENGINES} for field in ("ns", "median_us")}
            with patch("version_pair.resize_bench.measure", return_value=height), \
                    patch("version_pair.latency.measure", wraps=measure) as live:
                trial(ENGINES["ratty"], ENGINES["ratty"], swap, baseline, previous)
            roles = live.call_args.kwargs["roles"]
            self.assertEqual(roles["ghostty" if swap else "ratty"], "previous")
            self.assertEqual(roles["ratty" if swap else "ghostty"], "current")
            mapping = live.call_args.kwargs["decoders"]
            self.assertIs(mapping["ghostty" if swap else "ratty"], baseline)
            renderers = live.call_args.kwargs["renderers"]
            self.assertIs(renderers["ghostty" if swap else "ratty"], previous)
            self.assertIs(renderers["ratty" if swap else "ghostty"], Canvas)
            self.assertEqual(previous.call_count, 6)
            self.assertEqual(baseline.call_count, (len(KEYS) + 1) * 6)

    def test_version_ratios_preserve_pairing_and_reject_output_drift(self):
        from version_pair import summarize

        trials = []
        for old, new in [(10, 20), (100, 100)]:
            height = dict(sha256="resize", median_us=dict(previous=old, current=new))
            times = {role: {name: dict(p95=value * 1000) for name in METRICS}
                     for role, value in height["median_us"].items()}
            live = dict(input_sha256="input", frames_sha256="frames", pixels_sha256="pixels",
                        summary_ns=times)
            trials.append(dict(height=height, neovim=live))
        summary, changes = summarize(trials)
        self.assertEqual(summary["current"]["neovim_extract_p95"], 60)
        self.assertEqual(summary["previous"]["height"], 55)
        self.assertEqual(changes, dict.fromkeys(["height", *(f"neovim_{m}_p95" for m in METRICS)], 50))
        trials[1]["neovim"]["pixels_sha256"] = "different"
        with self.assertRaisesRegex(ValueError, "Output changed"):
            summarize(trials)

    def test_height_percentiles_keep_directions_and_pairs_separate(self):
        sizes = [(96, 16), (96, 40), (96, 26)]
        trials = []
        for scale in (1, 2):
            current = [v for i in range(1, 32) for v in (i * scale, 5, 20)]
            previous = [v for i in range(1, 32) for v in (i, 10, 20)]
            trials.append(dict(current=dict(height_ns=current), previous=dict(height_ns=previous)))
        shrink, grow, restore = height_transitions(sizes, trials)
        self.assertEqual((shrink["before"], shrink["after"]), (sizes[-1], sizes[0]))
        self.assertEqual(shrink["p50"]["previous_ns"], 16)
        self.assertEqual(shrink["p95"], dict(current_ns=45, previous_ns=30, change_pct=50,
                                            q1_pct=25, q3_pct=75))
        self.assertEqual(grow["p50"]["change_pct"], -50)
        self.assertEqual(restore["p95"]["change_pct"], 0)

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

    def test_damage_across_suffix_blocks_and_cursor_only_updates(self):
        canvas = Canvas()
        cache = {}
        with session("ratty") as exchange:
            for col in (1, 15, 16, 17, 31, 32, 33, 79, 80, 81, 95):
                move = f"\x1b[2;{col}H".encode()
                for step in (move + "界".encode(), b"\x1b[D", move, b"X", b"\x1b[K"):
                    raw = exchange(step)[2]
                    canvas.paint(decode(raw, row_cache=cache, grouped=True))
                    full = Canvas()
                    full.paint(decode(raw))
                    self.assertEqual(pixels(canvas), pixels(full), (col, step))

    def test_default_ascii_tiles_match_explicit_pango_colors(self):
        canvas = Canvas()
        direct = Canvas()
        with session("ratty") as exchange:
            raw = exchange(bytes(range(32, 127)) + b"\x1b[?25l")[2]
            state = decode(raw)
            def explicit(cell):
                text, width, fg, bg, ul, flags, underline = cell
                if text and fg == bg == 256:
                    return text, width, 7, 0, ul, flags, underline
                return cell

            for step in [None, b"\r\x1b[1;3mXYZ", b"\x1b[m\rABC", "界".encode(), b"\rabcde"]:
                if step:
                    state = decode(exchange(step)[2])
                canvas.paint(state)
                direct.paint(dict(state, cells=list(map(explicit, state["cells"]))))
                self.assertEqual(pixels(canvas), pixels(direct))
                self.assertEqual(len(canvas.ascii_tiles), 95)
                self.assertEqual(direct.ascii_tiles, {})

    def test_layout_caches_keep_styles_and_strings_independent(self):
        from raster import Pango

        canvas = Canvas()
        for bold in (0, 1):
            for italic in (0, 4):
                a = canvas.layout("a", bold, italic)
                b = canvas.layout("界", bold, italic)
                self.assertEqual((a.get_text(), b.get_text()), ("a", "界"))
                self.assertEqual(a.get_context(), b.get_context())
                font = a.get_font_description()
                self.assertEqual(font.get_weight() == Pango.Weight.BOLD, bool(bold))
                self.assertEqual(font.get_style() == Pango.Style.ITALIC, bool(italic))
        self.assertEqual(canvas.font.cache_info().misses, 4)
        self.assertEqual(canvas.layout.cache_info().maxsize, 512)

    def test_cursor_edits_check_both_sides_and_restore_paper(self):
        for name in ENGINES:
            canvas = Canvas()
            cache = {}
            with session(name) as exchange:
                for step in (b"abc", b"d", b"\x1b[44mE", b"\x1b[D", b"\x1b[mX",
                             b"\x1b[7mY", b"\x1b[mZ\x1b[1;1HQ", b"A\x1b[90GB",
                             b"\x1b[96G", b"!", b"\x1b[?25l", b"\x1b[?25h", b"\x1b[2J"):
                    raw = exchange(step)[2]
                    view = decode(raw, row_cache=cache, grouped=True)
                    canvas.paint(view)
                    fresh = Canvas()
                    fresh.paint(decode(raw))
                    self.assertEqual(pixels(canvas), pixels(fresh), (name, step))
                    canvas.paint(view)
                    self.assertEqual(pixels(canvas), pixels(fresh), (name, step))

    def test_shifted_suffix_reuse_checks_later_edits_and_truncation(self):
        from unittest.mock import patch
        import probes

        cache = {}
        with session("ratty") as exchange:
            raw = exchange(b"x" * 90)[2]
            first = decode(raw, row_cache=cache, grouped=True)
            raw = exchange("\r界e\u0301".encode())[2]
            with patch("probes._cells", wraps=probes._cells) as cells:
                second = decode(raw, row_cache=cache, grouped=True)
            self.assertEqual(second, decode(raw, grouped=True))
            self.assertEqual(cells.call_count, 1)
            self.assertIs(second["cell_rows"][0][6], first["cell_rows"][0][6])
            raw = exchange(b"\rY\x1b[1;42HZ\x1b[1;96HQ")[2]
            changed = decode(raw, row_cache=cache, grouped=True)
            self.assertEqual(changed, decode(raw, grouped=True))
            self.assertEqual(changed["cell_rows"][0][95][0], "Q")
            with self.assertRaises(ValueError):
                decode(raw[:-1], row_cache=cache, grouped=True)

    def test_partial_row_cache_handles_variable_lengths_and_widths(self):
        from probes import CELL, META

        def frame(texts):
            data = bytes(4) + META.pack(0, 0, 1, 0, 0, 0) + bytes(1)
            for text in texts:
                data += CELL.pack(1, 256, 256, 256, 0, 0, len(text)) + text
            return data

        cache = {}
        texts = [b"x"] * 29
        previous = None
        for col, glyph in [(11, "e\u0301"), (12, "界"), (11, ""), (28, "❤️")]:
            texts[col] = glyph.encode()
            raw = frame(texts)
            dims = dict(cols=len(texts), rows=1)
            for cut in (1, len(texts[-1]) + 1):
                with self.assertRaises(ValueError):
                    decode(raw[:-cut], row_cache=cache, **dims)
            view = decode(raw, row_cache=cache, grouped=True, **dims)
            self.assertEqual(view, decode(raw, grouped=True, **dims))
            self.assertEqual(decode(raw, row_cache=cache, **dims), decode(raw, **dims))
            current = view["cell_rows"][0]
            if previous:
                self.assertIs(current[0 if col >= 12 else -1], previous[0 if col >= 12 else -1])
                self.assertIsNot(current[col], previous[col])
            previous = current
        with self.assertRaises(UnicodeDecodeError):
            decode(frame([b"\xff"] + texts[1:]), row_cache=cache, **dims)
        for cols in (10, 29, 13):
            raw = frame(texts[:cols])
            self.assertEqual(decode(raw, row_cache=cache, rows=1, cols=cols),
                             decode(raw, rows=1, cols=cols))

    def test_cached_rows_track_wraps_and_moving_text_offsets(self):
        cache = {}
        with session("ratty", 10) as probe:
            cols, rows = 24, 14
            for step in [(cols, rows), b"row\r\n" * 25, b"\x1b[H" + b"x" * cols,
                         b"y", b"\x1b[1;1H" + "界\u0301".encode(),
                         b"\x1b[6;23Habc", b"\x1b[13;2HX", (24, 12), (25, 13), (25, 14)]:
                if isinstance(step, tuple):
                    cols, rows = step
                raw = probe(step)[2]
                dims = dict(grouped=True, cols=cols, rows=rows)
                expected = decode(raw, **dims)
                for _ in range(2):
                    self.assertEqual(decode(raw, row_cache=cache, **dims), expected)
                for bad in [raw[:-1], raw[:len(raw) // 3], raw + b"x"]:
                    with self.assertRaises(ValueError):
                        decode(bad, row_cache=cache, **dims)

    def test_group_hits_preserve_offsets_and_do_not_alias_lists(self):
        from unittest.mock import patch
        import probes

        cache = {}
        with session("ratty") as exchange:
            exchange((8, 9))
            raw = exchange(b"row\r\n" * 8)[2]
            dims = dict(grouped=True, cols=8, rows=9)
            expected = decode(raw, **dims)
            view = decode(raw, row_cache=cache, **dims)
            view["wraps"].clear()
            view["cell_rows"].clear()
            with patch("probes._cached_row", wraps=probes._cached_row) as row:
                self.assertEqual(decode(raw, row_cache=cache, **dims), expected)
                row.assert_not_called()
                changed = exchange("\x1b[4;1H界".encode())[2]
                self.assertEqual(decode(changed, row_cache=cache, **dims), decode(changed, **dims))
                self.assertEqual(row.call_count, 4)
            for height in (8, 10, 9):
                raw = exchange((8, height))[2]
                dims["rows"] = height
                self.assertEqual(decode(raw, row_cache=cache, **dims), decode(raw, **dims))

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
                self.assertGreater(report["summary_ns"][engine]["decode"]["p95"], 0)
                for sample in report["samples_ns"][engine]:
                    times = dict(zip(METRICS, sample, strict=True))
                    self.assertLessEqual(times["paint"] + times["decode"], times["total"])


if __name__ == "__main__":
    unittest.main()
