"""Sanity checks for the harness and both optimized binaries."""
import unittest

import resize_bench
from measure import measure_memory, sample
from probes import ENGINES, decode, differences, run, session
from verify import compare, trace_info


class TestRedraw(unittest.TestCase):
    def test_redraw_outputs_across_chunk_sizes(self):
        from paired import redraw_workloads
        patterns = dict(redraw_workloads(4096))
        self.assertEqual(set(patterns), {"plain", "indexed", "rgb", "wide"})
        for name, data in patterns.items():
            self.assertIn(b"\r\x1b[2K", data)
            self.assertLessEqual(len(data), 4096)
            self.assertGreater(len(data), 4000)
            outputs = [run(engine, data, chunk, 0)[1]
                       for engine in ENGINES for chunk in (1, 64, 16384)]
            self.assertEqual(len(set(outputs)), 1, name)

    def test_paired_redraw_order_and_mismatch(self):
        import json
        from pathlib import Path
        from tempfile import TemporaryDirectory
        from unittest.mock import patch
        import paired

        original = ENGINES["ratty"]
        old = ENGINES["ghostty"].resolve()
        order = []

        def trial(*args):
            order.append(ENGINES["ratty"])
            return (75 if order[-1] == original else 100), b"ok"

        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "report.json"
            args = ["paired", str(old), "--redraw", "--pairs", "2", "--json", str(path)]
            with patch("sys.argv", args), patch("paired.os.sched_setaffinity"), \
                    patch("paired.run", side_effect=trial), patch("builtins.print"):
                paired.main()
            report = json.loads(path.read_text())
            self.assertFalse(report["graphics"])
            self.assertEqual(len(report["ingestion"]), 16)
            self.assertEqual(order, [old, original, original, old] * 16)
            for case in report["ingestion"].values():
                self.assertEqual(case["timings"]["feed_ns"]["change_pct"], -25)
            path.unlink()
            with patch("sys.argv", args), patch("paired.os.sched_setaffinity"), \
                    patch("paired.run", side_effect=[(1, b"x"), (1, b"y")] * 2):
                with self.assertRaisesRegex(ValueError, "Different outputs"):
                    paired.main()
            self.assertFalse(path.exists())
            self.assertEqual(ENGINES["ratty"], original)


class TestCpuTrend(unittest.TestCase):
    def baseline(self):
        import cpu_trend
        return cpu_trend.read_report(cpu_trend.BASELINE)

    def test_published_cpu_gate(self):
        from cpu_trend import LEGACY_SHA
        row = self.baseline()
        self.assertEqual(row["source_sha256"], LEGACY_SHA)
        self.assertEqual(row["model"], "AMD EPYC 9V74 80-Core Processor")
        self.assertEqual(len(row["metrics"]), 14)
        self.assertEqual(len(row["metrics"]["scrollback/height_p95"]["cpus"]), 3)

    def test_published_gates_share_the_release_probe(self):
        from cpu_trend import PUBLISHED, read_report, trend
        reports = [read_report(path) for path in PUBLISHED]
        self.assertEqual([r["source_sha256"] for r in reports], list(PUBLISHED.values()))
        result = trend(reports)
        self.assertTrue(all(link["shared_probe"] for link in result["links"]))
        # The first and fourth reports share a CPU model. The intervening
        # pair uses a different one, so a range cannot skip over them.
        self.assertEqual(reports[0]["model"], reports[3]["model"])
        self.assertNotEqual(reports[0]["model"], reports[1]["model"])
        self.assertNotEqual(reports[3]["model"], reports[4]["model"])
        self.assertNotEqual(reports[4]["model"], reports[5]["model"])
        self.assertEqual(reports[6]["model"], reports[0]["model"])
        self.assertNotEqual(reports[5]["model"], reports[6]["model"])
        self.assertNotEqual(reports[6]["model"], reports[7]["model"])
        self.assertEqual(reports[7]["model"], reports[8]["model"])
        self.assertEqual(len(result["links"]), 8)
        for spans in result["comparable_ranges"].values():
            self.assertEqual([(s["first_report"], s["last_report"]) for s in spans], [(1, 2), (7, 8)])
        self.assertTrue(all(v is None for v in result["cumulative_elapsed_pct"].values()))

    def test_cumulative_change_requires_unbroken_history(self):
        from cpu_trend import trend
        reports = [self.baseline() for _ in range(3)]
        key = "scrollback/height_p95"
        for i, report in enumerate(reports):
            report["binaries"] = dict(previous=str(i) * 64, current=str(i + 1) * 64)
            report["metrics"][key]["current_ns"] = (100, 150, 120)[i]
        self.assertAlmostEqual(trend(reports)["cumulative_elapsed_pct"][key], 20)
        reports[1]["metrics"][key]["signature"] = "0" * 64
        changes = trend(reports)["cumulative_elapsed_pct"]
        self.assertIsNone(changes[key])
        self.assertEqual(changes["populated/height_p50"], 0)
        reports[1]["model"] = None
        self.assertTrue(all(v is None for v in trend(reports)["cumulative_elapsed_pct"].values()))

    def test_comparable_ranges_stop_at_gaps_and_resume_independently(self):
        from cpu_trend import trend
        reports = [self.baseline() for _ in range(6)]
        key = "scrollback/height_p95"
        for i, r in enumerate(reports):
            r["binaries"] = dict(previous=str(i) * 64, current=str(i + 1) * 64)
            r["metrics"][key]["current_ns"] = 100 * (i + 1)
        reports[2]["binaries"]["previous"] = "a" * 64
        reports[3]["metrics"][key]["signature"] = "b" * 64
        result = trend(reports)
        spans = result["comparable_ranges"][key]
        self.assertEqual([(s["first_report"], s["last_report"]) for s in spans], [(0, 1), (4, 5)])
        self.assertAlmostEqual(spans[0]["elapsed_change_pct"], 100)
        self.assertAlmostEqual(spans[1]["elapsed_change_pct"], 20)
        self.assertIsNone(result["cumulative_elapsed_pct"][key])
        other = result["comparable_ranges"]["populated/height_p50"]
        self.assertEqual([(s["first_report"], s["last_report"]) for s in other], [(0, 1), (2, 5)])
        reports[1]["model"] = None
        reports[4]["model"] = None
        self.assertEqual(trend(reports)["comparable_ranges"][key], [])

    def test_published_gate_tampering(self):
        from unittest.mock import patch
        from cpu_trend import PUBLISHED, read_report
        for path in PUBLISHED:
            with patch.object(type(path), "read_bytes", return_value=b"{}"):
                with self.assertRaisesRegex(ValueError, "baseline digest"):
                    read_report(path)

    def test_linked_cpu_runs(self):
        from cpu_trend import trend
        old, new = self.baseline(), self.baseline()
        new["binaries"] = dict(previous=old["binaries"]["current"], current="0" * 64)
        key = "scrollback/height_p95"
        old["metrics"][key]["current_ns"] = 100
        new["metrics"][key].update(previous_ns=125, current_ns=75)
        result = trend([old, new, old])
        self.assertEqual(len(result["links"]), 2)
        row = result["links"][0]["metrics"][key]
        self.assertEqual(row["anchor_change_pct"], 25)
        self.assertEqual(row["elapsed_change_pct"], -25)
        self.assertIsNone(result["links"][1]["metrics"][key]["elapsed_change_pct"])
        with self.assertRaises(ValueError):
            trend([old])

    def test_skip_unrelated_measurements(self):
        from cpu_trend import trend
        old, new = self.baseline(), self.baseline()
        new["binaries"]["previous"] = old["binaries"]["current"]
        key = "populated/height_p50"
        new["metrics"][key]["signature"] = "0" * 64
        metrics = trend([old, new])["links"][0]["metrics"]
        self.assertIsNone(metrics[key]["elapsed_change_pct"])
        self.assertIsNotNone(metrics["scrollback/height_p50"]["elapsed_change_pct"])
        for model in ["other", None]:
            new["model"] = model
            link = trend([old, new])["links"][0]
            self.assertFalse(link["same_model"])
            self.assertTrue(all(m["anchor_change_pct"] is None for m in link["metrics"].values()))
        old["model"] = None
        self.assertFalse(trend([old, new])["links"][0]["same_model"])

    def test_missing_confirmation(self):
        import json
        from unittest.mock import Mock
        from cpu_trend import BASELINE, read_report
        from native_gate import evaluate
        report = json.loads(BASELINE.read_bytes())
        case = report["samples"]["0"]["short-0-64"]
        first = case["attempts"][0]
        for pair in first["pairs"]:
            pair["current"]["feed"] = pair["previous"]["feed"] * 2
        first["stats"] = evaluate(first["pairs"])
        case.update(attempts=[first], failed=["feed"])
        source = Mock()
        source.read_bytes.return_value = json.dumps(report).encode()
        with self.assertRaisesRegex(ValueError, "Missing or inconsistent confirmation"):
            read_report(source)

    def test_reject_modified_cpu_samples(self):
        import json
        from unittest.mock import Mock
        from cpu_trend import BASELINE, read_report
        for field in ("digest", "cpus", "signature", "pairs", "stats", "summary",
                      "workloads", "failed", "attempts", "confirmation"):
            report = json.loads(BASELINE.read_bytes())
            cases = report["samples"]["0"]
            case = cases["short-0-64"]
            attempt = case["attempts"][0]
            if field == "digest":
                report["binaries"]["current"] = "bad"
            elif field == "cpus":
                report["cpus"].append(0)
            elif field == "signature":
                case["signature"] = "0" * 64
            elif field == "pairs":
                attempt["pairs"].pop()
            elif field == "stats":
                attempt["stats"]["feed"]["change_pct"] = 42
            elif field == "summary":
                report["summary"].clear()
            elif field == "workloads":
                cases.pop("populated")
            elif field == "failed":
                case["failed"] = ["feed"]
            elif field == "attempts":
                case["attempts"] = []
            else:
                case["attempts"] = [attempt, attempt]
            source = Mock()
            source.read_bytes.return_value = json.dumps(report).encode()
            with self.subTest(field=field), self.assertRaises(ValueError):
                read_report(source)


class TestCpuGate(unittest.TestCase):
    def test_affinity_selection(self):
        from cpu_gate import select_cpus
        self.assertEqual(select_cpus({4}), [4])
        self.assertEqual(select_cpus({4, 8}), [4, 8])
        self.assertEqual(select_cpus({1, 5, 11, 13, 16}), [1, 11, 16])
        self.assertEqual(select_cpus({3, 8, 9}, [9, 3]), [9, 3])
        for invalid in ([], [3, 3], [7]):
            with self.assertRaises(ValueError):
                select_cpus({3, 8}, invalid)

    def test_affinity_restored_on_failure(self):
        from unittest.mock import patch, call
        import cpu_gate
        with patch.object(cpu_gate.os, "sched_getaffinity", return_value={4, 9}), \
             patch.object(cpu_gate.os, "sched_setaffinity") as pin, \
             patch.object(cpu_gate, "measure_cpu", side_effect=RuntimeError("mismatch")):
            with self.assertRaisesRegex(RuntimeError, "mismatch"):
                cpu_gate.collect({})
            self.assertEqual(pin.call_args_list, [call(0, {4}), call(0, {4, 9})])

    def test_height_frame_digest_and_role_order(self):
        from cpu_gate import height_trial
        from hashlib import sha256
        paths = dict(previous=ENGINES["ratty"], current=ENGINES["ghostty"])
        sizes = [(96, 16), (96, 40), (96, 26)]
        a, first = height_trial(paths, b"example\r\n" * 600, sizes, False)
        b, second = height_trial(paths, b"example\r\n" * 600, sizes, True)
        c, _ = height_trial(paths, b"changed\r\n" * 600, sizes, False)
        self.assertEqual(a, b)
        self.assertNotEqual(a, c)
        self.assertNotEqual(a, sha256().hexdigest())
        self.assertEqual(list(first), ["previous", "current"])
        self.assertEqual(list(second), ["current", "previous"])

    def test_per_transition_nearest_ranks(self):
        from cpu_gate import height_metrics
        sizes = [(96, 16), (96, 40), (96, 26)]
        times = [x for i in range(1, 32) for x in (i, i + 40, i + 80)]
        self.assertEqual(height_metrics(times, sizes),
                         dict(height_p50=56, height_p95=107,
                              to_16_p95=30, to_40_p95=70, to_26_p95=110))
        for invalid in (times[:-1], [0] + times[1:]):
            with self.assertRaises(ValueError):
                height_metrics(invalid, sizes)

    @staticmethod
    def cases(*failed):
        stats = {k: dict(change_pct=40 if k in failed else 0) for k in ("a", "b")}
        return {"case": dict(attempts=[dict(stats=stats)], failed=failed, signature="pixels")}

    def test_majority_requires_the_same_metric(self):
        from cpu_gate import summarize
        samples = {"0": self.cases("a"), "1": self.cases("b")}
        self.assertFalse(summarize(samples)["case/a"]["failed"])
        samples["4"] = self.cases("a")
        result = summarize(samples)
        self.assertTrue(result["case/a"]["failed"])
        self.assertEqual(result["case/a"]["median_pct"], 40)
        self.assertEqual(result["case/b"]["confirmed"], ["1"])
        self.assertFalse(result["case/b"]["failed"])

    def test_mismatched_cpu_results_fail(self):
        from cpu_gate import summarize
        for key in ("signature", "stats", "workload"):
            other = self.cases()
            if key == "signature":
                other["case"]["signature"] = "changed"
            elif key == "stats":
                del other["case"]["attempts"][0]["stats"]["a"]
            else:
                other["other"] = other.pop("case")
            with self.assertRaises(ValueError):
                summarize({"0": self.cases(), "1": other})
        with self.assertRaises(ValueError):
            summarize({})


class TestNativeGate(unittest.TestCase):
    @staticmethod
    def pair(swap, current=100, tail=100):
        rows = dict(previous=dict(feed=100, image_p95=100),
                    current=dict(feed=current, image_p95=tail))
        return dict(reversed(list(rows.items()))) if swap else rows

    def test_requires_complete_alternating_measurements(self):
        from native_gate import PAIRS, evaluate
        valid = [self.pair(i % 2) for i in range(PAIRS)]
        self.assertFalse(evaluate(valid)["feed"]["flagged"])
        for invalid in (valid[1:], valid[::-1], [{}] * PAIRS,
                        [self.pair(False, 0), *valid[1:]],
                        [self.pair(False, float("nan")), *valid[1:]],
                        [dict(previous={}, current={}), *valid[1:]]):
            with self.assertRaises(ValueError):
                evaluate(invalid)

    def test_confirmation_requires_the_same_metric(self):
        from native_gate import PAIRS, compare

        def check(first, repeat):
            samples = iter(first + repeat)
            return compare("synthetic", lambda swap: ("hash", self.pair(swap, *next(samples))))

        slow = [(116, 126)] * PAIRS
        self.assertEqual(check(slow, [(115, 126)] * PAIRS)["failed"], ["image_p95"])
        self.assertEqual(check(slow, [(116, 125)] * PAIRS)["failed"], ["feed"])
        self.assertEqual(check([(116, 100)] * PAIRS, [(100, 126)] * PAIRS)["failed"], [])
        noisy = slow[:9] + [(100, 100)] * 3
        self.assertEqual(len(check(noisy, [])["attempts"]), 1)

    def test_signatures_and_metrics_must_be_stable_across_attempts(self):
        from native_gate import PAIRS, compare
        hashes = iter(["frame"] * PAIRS + ["changed"])
        with self.assertRaisesRegex(ValueError, "output changed"):
            compare("synthetic", lambda swap: (next(hashes), self.pair(swap, 130)))
        def changed(swap):
            pair = self.pair(swap, 130)
            if changed.calls >= PAIRS:
                for row in pair.values():
                    del row["image_p95"]
            changed.calls += 1
            return "frame", pair
        changed.calls = 0
        with self.assertRaisesRegex(ValueError, "metrics changed"):
            compare("synthetic", changed)

    def test_probe_mapping_is_restored_after_disagreement(self):
        from native_gate import adjacent
        original = dict(ENGINES)
        with self.assertRaisesRegex(ValueError, "differs between releases"):
            adjacent(dict(previous="a", current="b"), True, lambda: (ENGINES["ratty"], {"feed": 1}))
        self.assertEqual(ENGINES, original)


class TestReleaseGate(unittest.TestCase):
    def test_invalid_output(self):
        from release_gate import decode
        for data in (b"", b"1 " * 30 + b"\nstate", b"1 " * 31 + b"\n",
                     b"1 " * 30 + b"0\nstate", b"bad\nstate"):
            with self.assertRaises(ValueError):
                decode(data)

    def test_changed_output(self):
        from release_gate import compare
        with self.assertRaisesRegex(ValueError, "snapshot mismatch"):
            compare("primary", lambda args, timeout: b"1 " * 31 + b"\n" + bytes(args[0]))

    def test_budget_and_confirmation(self):
        import release_gate as gate

        def trial(slow_pairs, first, second):
            order = []

            def run(args, timeout):
                attempt, pos = divmod(len(order), 2 * gate.PAIRS)
                order.append(args[0])
                if args[0] == gate.PROBES["current"] and pos // 2 < slow_pairs:
                    samples = (first, second)[attempt]
                else:
                    samples = [100] * 31
                return b" ".join(str(n).encode() for n in samples) + b"\nstate"

            result = gate.compare("scrollback", run)
            old, new = gate.PROBES.values()
            self.assertEqual(order, [old, new, new, old] * (len(order) // 4))
            return result

        both = [130] * 31
        tail = [100] * 29 + [130] * 2
        median_only = [116] * 31
        self.assertEqual(len(trial(9, both, both)["attempts"]), 1)
        self.assertEqual(trial(10, both, both)["failed"], ["p50", "p95"])
        self.assertEqual(trial(12, tail, median_only)["failed"], [])
        self.assertEqual(trial(12, both, tail)["failed"], ["p95"])
        self.assertEqual(trial(12, both, median_only)["failed"], ["p50"])
        self.assertEqual(len(trial(12, [115] * 29 + [125] * 2, both)["attempts"]), 1)


class TestRepaint(unittest.TestCase):
    def test_batches_compare_pixels_across_releases_and_layer_selections(self):
        from repaint import CALLS, collect

        paths = dict(previous="old", current="new")
        order = []
        def run(args, timeout):
            binary, name, calls = args
            order.append(binary)
            self.assertEqual(int(calls), CALLS[name])
            return b"1 " * 31 + b"\n" + (b"all" if name == "typing" else name.removeprefix("last-").encode())

        result = collect(paths, run)
        self.assertEqual(order, ["old", "new", "new", "old"] * 30)
        self.assertEqual(result["all"]["attempts"][0]["stats"]["p95"]["change_pct"], 0)
        self.assertNotEqual(result["lower"]["pixels_sha256"], result["all"]["pixels_sha256"])
        with self.assertRaisesRegex(ValueError, "snapshot mismatch"):
            collect(paths, lambda args, timeout: b"1 " * 31 + b"\n" + args[0].encode())
        with self.assertRaisesRegex(ValueError, "different pixels"):
            collect(paths, lambda args, timeout: b"1 " * 31 + b"\npixels")
        for case in ("last-all", "last-lower"):
            with self.subTest(case=case), self.assertRaisesRegex(ValueError, "Retained layers changed"):
                def corrupt(args, timeout):
                    return run(args, timeout) + (b"!" if args[1] == case else b"")
                collect(paths, corrupt)
        with self.assertRaisesRegex(ValueError, "Typing changed"):
            collect(paths, lambda args, timeout: b"1 " * 31 + b"\n" + args[1].encode())


class TestProbes(unittest.TestCase):
    def test_frame_cache_tracks_style_wrap_and_replacement(self):
        with session("ratty", 1000) as a, session("ghostty", 1000) as b:
            for raw in [(8, 3), b"\x1b[31mabcdefgH", b"i", b"\x1b[H\x1b[32mabcdefgH",
                        b"\x1b[2;1HabcdefgH", b"\x1b[?1049h", b"\x1b[?1049l",
                        "a\u0301界".encode(), b"\x1b[2J", (12, 3), b"\x1b[Hreplaced",
                        b"\x1b[2;1Ha", "\u0301".encode(), b"\x1b[1;1H", (12, 2), (12, 3),
                        b"\x1b[3;1Hnext\r\nrow", b"\x1bc", b"reset"]:
                self.assertEqual(a(raw)[2], b(raw)[2], raw)

    def test_cached_duplicate_rows_change_independently(self):
        with session("ratty") as a, session("ghostty") as b:
            for raw in [(8, 6), b"abcdefghabcdefgh", b"i", b"\x1b[1;1HX", b"\x1b[5;1HY",
                        b"\x1b[4;1HZ", b"\x1b[2J", b"\x1b[6;2HQ", (8, 3), (8, 6)]:
                self.assertEqual(a(raw)[2], b(raw)[2], raw)

    def test_behavior_review(self):
        import behavior
        import re
        import json
        from unittest.mock import patch

        baseline = json.loads(behavior.BASELINE.read_text())
        matrix = (behavior.ROOT / "COMPATIBILITY.md").read_text()
        features = baseline["features"]
        self.assertEqual(behavior.check_matrix(features, matrix), baseline["excluded"])
        for bad in (matrix.replace("Legacy keyboard", "Unknown"), matrix + matrix,
                    matrix.replace("Session persistence | Partial", "Session persistence | Matched"),
                    matrix.replace("named traces match", "named traces differ"),
                    re.sub(r"makes [\d,]+ comparisons", "makes 0 comparisons", matrix),
                    re.sub(r"\| \d+/\d+ \|", "| 0/0 |", matrix, count=1)):
            with self.assertRaises(ValueError):
                behavior.check_matrix(features, bad)
        trace = next(t for t in behavior.cases() if t[1] == "kitty-before-metrics")
        self.assertTrue(behavior.replay(*trace)["matched"])
        with self.assertRaisesRegex(ValueError, "duplicate trace"):
            behavior.report([trace, (trace[0], "renamed", trace[2])], matrix)
        with patch.object(behavior, "observe", side_effect=[b"a", b"a", b"left", b"right"]):
            with self.assertRaisesRegex(ValueError, "step 2"):
                behavior.replay(*trace)
        with patch.object(behavior, "observe", side_effect=[b"left", b"right"]):
            with self.assertRaisesRegex(ValueError, "step 1"):
                behavior.replay(*trace)

    def test_reflow_pairs_insert_exactly_one_checkpoint(self):
        import behavior
        from collections import Counter

        traces = list(behavior.reflow_checkpoint_cases())
        checkpoint = behavior.Host(b"V")
        groups = Counter()
        for live, restored in zip(traces[::2], traces[1::2], strict=True):
            feature, name, steps = live
            groups[feature] += 1
            self.assertEqual(restored[:2], ("Session persistence", "resume-" + name))
            self.assertNotIn(checkpoint, steps)
            self.assertEqual(restored[2].count(checkpoint), 1)
            self.assertEqual([s for s in restored[2] if s != checkpoint], steps)
        self.assertEqual(groups, dict.fromkeys(["Unicode", "Screen switching", "Resize and history",
                                               "Text extraction and selection"], 256))
        for name in ("cluster-edge-5-0-l-0", "resume-cluster-edge-5-0-l-0",
                     "resume-hidden-reflow-1049-5-3--1-1"):
            trace = next(t for t in traces if t[1] == name)
            self.assertTrue(behavior.replay(*trace)["matched"])

    def test_resize_chains_preserve_the_live_requests_across_restore(self):
        from collections import Counter
        import behavior

        traces = list(behavior.resize_chain_cases())
        self.assertEqual(len({tuple(t[2]) for t in traces}), 2048)
        self.assertEqual(len({t[1] for t in traces}), 2048)
        counts = Counter()
        for live, restored in zip(traces[::2], traces[1::2], strict=True):
            feature, name, steps = live
            counts[feature] += 1
            self.assertEqual(restored[:2], ("Session persistence", "resume-" + name))
            checkpoint = behavior.Host(b"V")
            self.assertEqual(restored[2].count(checkpoint), 1)
            cut = restored[2].index(checkpoint)
            self.assertTrue(0 < cut < len(steps))
            self.assertEqual(restored[2][:cut] + restored[2][cut + 1:], steps)
        self.assertEqual(counts, {"Resize and history": 512, "Unicode": 256,
                                  "ANSI and DEC transitions": 256})
        for index in range(0, 2048, 512):
            for trace in traces[index:index + 2]:
                self.assertTrue(behavior.replay(*trace)["matched"])
            self.assertTrue(behavior.replay(*traces[index + 1], ghostty_wrap=True)["matched"])

    def test_policy_accounting(self):
        import behavior
        import json

        baseline = json.loads(behavior.BASELINE.read_text())
        primary = baseline["features"]["Session persistence"]
        second = baseline["ghostty_restore"]
        self.assertEqual([(t["name"], t["steps"]) for t in primary],
                         [(t["name"], t["steps"]) for t in second["persistence"]])
        self.assertEqual(second["extra_comparisons"], sum(t["steps"] for t in primary) * len(behavior.CHUNKS))
        self.assertEqual(second["shared"] + len(primary), baseline["traces"])
        self.assertEqual(second["matched"], baseline["traces"])
        for first, other in zip(primary, second["persistence"], strict=True):
            self.assertTrue(other["matched"])
            self.assertEqual(first == other, first["name"] not in behavior.LIVE_WRAP_DIFFERENCES)
        for name, raw in [("Session persistence", b"V\1"), ("Session persistence", b"J"),
                          ("Search", b"V")]:
            with self.assertRaisesRegex(ValueError, "policy-neutral"):
                behavior.report([(name, "bad", [behavior.Host(raw)])], "")

    def test_repeat_after_motion(self):
        from behavior import CHUNKS, cases, observe
        from probes import decode, session

        steps = next(s for _, n, s in cases() if n == "repeat-after-motion")
        for chunk in CHUNKS:
            for name in ("ratty", "ghostty"):
                with self.subTest(engine=name, chunk=chunk), session(name, 128, chunk=chunk) as engine:
                    for step in steps:
                        frame = observe(engine, step)
                    view = decode(frame)
                    self.assertEqual(view["cursor"], (2, 1, 1))
                    self.assertEqual("".join(cell[0] for cell in view["cells"]), "abccc")

    def test_resize_pools(self):
        from hashlib import sha256
        import resize_pools

        for name, history, alternate in resize_pools.CASES:
            with self.subTest(name=name):
                result = resize_pools.compare(ENGINES["ghostty"], 2, history, alternate,
                                              saved=name == "saved", populated=name == "populated")
                if name in ("populated", "scrollback"):
                    body = next(resize_bench.workloads())[1] if name == "populated" else b"example\r\n" * 600
                    self.assertEqual(result["input_sha256"], sha256(body).hexdigest())
                self.assertEqual(result["saved"], name == "saved")
                self.assertEqual([t["first"] for t in result["trials"]], ["previous", "current"])
                self.assertEqual([t["after"] for t in result["transitions"]], resize_pools.SIZES)
                for t in result["trials"]:
                    for role in ("current", "previous"):
                        self.assertEqual(len(t[role]["height_ns"]), 93)

    def test_single_row_resizes_keep_both_directions_separate(self):
        import resize_pools
        sizes = resize_pools.SINGLE_ROW
        result = resize_pools.compare(ENGINES["ghostty"], 2, 1000, False, saved=True, sizes=sizes)
        steps = [(t["before"][1], t["after"][1]) for t in result["transitions"]]
        self.assertEqual(steps, [(26, 25), (25, 26), (26, 27), (27, 26)])
        for t in result["trials"]:
            for role in ("current", "previous"):
                self.assertEqual(len(t[role]["height_ns"]), 124)

    def test_hidden_cursor_mismatch_fails_after_timed_resizes(self):
        from contextlib import contextmanager
        from unittest.mock import patch
        from resize_bench import measure
        from probes import session

        @contextmanager
        def change_reply(name, *args, **kwargs):
            with session(name, *args, **kwargs) as exchange:
                def changed(step):
                    ns, extract, frame = exchange(step)
                    if name == "ghostty" and step == b"\x1b8\x1b[6n":
                        frame += b"!"
                    return ns, extract, frame
                yield changed

        with patch("resize_bench.session", change_reply), self.assertRaisesRegex(
                RuntimeError, "Unequal restored cursor"):
            measure(b"save\x1b7", [(96, 26)], 1, restore_cursor=True)

    def test_scrollback_soak(self):
        from soak import scrollback

        with self.assertRaises(ValueError):
            scrollback(0)
        tiny, samples = scrollback(1)
        self.assertEqual(tiny, dict(lines=1, batches=1, evicted=0, peak_history=0))
        self.assertGreater(samples[1], 0)
        history, samples = scrollback(8193)
        self.assertEqual(history["batches"], 9)
        self.assertGreater(history["evicted"], 0)
        self.assertGreater(history["peak_history"], 0)
        self.assertEqual(list(samples), [8192, 8193])

    def test_scrollback_soak_detects_a_changed_frame(self):
        from contextlib import contextmanager
        from unittest.mock import patch
        from soak import scrollback

        @contextmanager
        def corrupt_reference(engine, history):
            with session(engine, history) as exchange:
                def changed(step, **options):
                    feed, extract, raw = exchange(step, **options)
                    if engine == "ghostty" and isinstance(step, bytes):
                        raw = raw[:-1] + bytes([raw[-1] ^ 1])
                    return feed, extract, raw
                yield changed

        with patch("soak.session", corrupt_reference), self.assertRaisesRegex(AssertionError, "history feed"):
            scrollback(1024)

    def test_soak_growth(self):
        from soak import growth

        self.assertFalse(growth({100: 900, 1100: 1924})["exceeded"])
        spike = growth({100: 900, 1100: 1925, 2100: 900})
        self.assertTrue(spike["exceeded"])
        self.assertEqual(spike["growth_kib"], 1025)
        for samples in ({}, {100: 0}):
            with self.assertRaises(ValueError):
                growth(samples)

    def test_graphics_review(self):
        import graphics_regression as tracking
        import json
        from copy import deepcopy

        before = json.loads(tracking.BASELINE.read_text())
        for cpu in ("AMD EPYC 9V45 96-Core Processor", before["cpu"]):
            self.assertEqual(tracking.select_baseline({"cpu": cpu})["cpu"], cpu)
        after = deepcopy(before)
        after["median_delta_kib"] *= 2
        after["scenes"]["move"]["summary_ns"]["incremental"]["p95"] *= 2
        report = tracking.compare(before, after)
        self.assertEqual(sum(row["review"] for row in report["comparisons"]), 2)
        after["cpu"] = "different"
        report = tracking.compare(before, after)
        self.assertTrue(all(row["change_pct"] is None for row in report["comparisons"]))
        for field in ("sha256", "damaged_pixels", "usage"):
            changed = deepcopy(after)
            changed["scenes"]["move"][field] = None
            with self.assertRaises(ValueError):
                tracking.compare(before, changed)
        for changed in (dict(after, runs=0), dict(after, scenes={}), dict(after, median_delta_kib=0)):
            with self.assertRaises(ValueError):
                tracking.compare(before, changed)
        with self.assertRaises(ValueError):
            tracking.compare(before, after, 100)

    def test_regression_review(self):
        import regression

        def record(rate, digest="same"):
            return dict(cpu="test", chunk=64, throughput_history=0, workloads=dict(
                sample=dict(sha256=digest, median_mib_s=dict(ratty=rate, ghostty=100))))

        self.assertFalse(regression.compare(record(200), record(190), 15)[0]["review"])
        self.assertTrue(regression.compare(record(200), record(150), 15)[0]["review"])
        self.assertTrue(regression.compare(record(105), record(99), 15)[0]["review"])
        unmatched = regression.compare(record(200), dict(record(120), cpu="new"), 15)[0]
        self.assertFalse(unmatched["review"])
        self.assertIsNone(unmatched["change_pct"])
        self.assertIsNone(unmatched["ratty_change_pct"])
        self.assertTrue(regression.compare(record(200), dict(record(90), cpu="new"), 15)[0]["review"])
        for cpu in ("AMD EPYC 9V45 96-Core Processor", "AMD RYZEN AI MAX+ 395 w/ Radeon 8060S"):
            self.assertEqual(regression.select_baseline(dict(record(100), cpu=cpu))["cpu"], cpu)
        for invalid in (record(0), record(200, "changed"), dict(record(200), chunk=7),
                        dict(record(200), workloads={})):
            with self.assertRaises(ValueError):
                regression.compare(record(200), invalid, 15)

    def test_color_flags_and_replies(self):
        data = b"\x1b[1;3;4:3;58;2;3;4;5mA\x1b[6n\x07\x1b[5n"
        self.assertEqual(compare(data), {})
        for engine in ENGINES:
            state = decode(run(engine, data)[1])
            self.assertEqual(state["cells"][0], ("A", 0, 256, 256, 0x01030405, 13, 3))
            self.assertEqual(state["events"], b"P\x06\0\0\0\x1b[1;2RBP\x04\0\0\0\x1b[0n")
            self.assertEqual(trace_info(state["events"]), dict(replies=2, reply_bytes=10))

    def test_persistent_frames_match_unobserved_prefixes(self):
        blocks = [b"title\x07", b"\x1b[6n\x1b[3", b"2m\xE7", b"\x95\x8C",
                  b"\x1b[0m\x1b[?1049h", b"xyz\r\n" * 45, b"\x1b[?1049l", b"\x1b[5n"]
        with session("ratty") as ratty, session("ghostty") as ghostty:
            for invalid in (b"", bytes(65537)):
                with self.assertRaises(ValueError):
                    ratty(invalid)
            cumulative = b""
            trace = b""
            for block in blocks:
                cumulative += block
                feed, extract, frame = ratty(block)
                self.assertGreaterEqual(feed, 0)
                self.assertGreater(extract, 0)
                self.assertEqual(frame, ghostty(block)[2])
                current = decode(frame)
                trace += current["events"]
                current["events"] = trace
                self.assertEqual(current, decode(run("ratty", cumulative, history=0)[1]))

    def test_bulk_write_observes_the_same_ordered_events(self):
        with self.assertRaises(ValueError), session("ratty", chunk=0):
            pass
        data = "漢字\x1b[6n\x1b[31mA\x1b[5n".encode()
        for engine in ENGINES:
            with session(engine, chunk=1) as split, session(engine) as whole:
                self.assertEqual(split(data)[2], whole(data)[2])

    def test_history_content_and_printed_spaces(self):
        data = b" A\x1b[31m" + "界e\u0301".encode() + b"\x1b[0m" + b"\r\n" * 26
        self.assertEqual(compare(data), {})
        for name in ENGINES:
            view = decode(run(name, data)[1])
            self.assertEqual(view["history_wraps"], [0])
            cells = view["history_cells"]
            self.assertEqual([c[0] for c in cells[:6]], [" ", "A", "界", "", "e\u0301", ""])
            self.assertEqual(cells[2][1:3], (1, 1))
            self.assertEqual(cells[3][1:3], (2, 1))
            changed = decode(run(name, data.replace(b"A", b"B"))[1])
            self.assertEqual(differences(view, changed), {"history_cells": True})

    def test_distinguish_equal_length_outputs(self):
        def view(data):
            return decode(run("ratty", data)[1])
        left, right = view(b"\x1b[1mX"), view(b"\x1b[3mX")
        self.assertEqual(set(differences(left, right)), {"flags"})
        left["events"], right["events"] = b"B", b"C"
        self.assertIn("events", differences(left, right))

    def test_reference_margin_matches_a_fresh_snapshot(self):
        data = "abcd界".encode()
        with session("ghostty") as observed, session("ghostty") as fresh:
            observed((5, 3))
            fresh((5, 3))
            observed(data)
            frame = observed(b"\rX")[2]
            self.assertEqual(frame, fresh(data + b"\rX")[2])
            self.assertEqual(decode(frame, cols=5, rows=3)["cells"][4][1], 0)

    def test_large_coordinates(self):
        for engine in ENGINES:
            with session(engine) as exchange:
                for invalid in [(0, 3), (1, 65536), (2048, 2048), (4, 2, 0, 10)]:
                    with self.assertRaises(ValueError):
                        exchange(invalid)
                exchange((320, 260))
                view = decode(exchange(b"\x1b[260;320HZ")[2], cols=320, rows=260)
                self.assertEqual(view["cursor"], (319, 259, 1))
                self.assertEqual(view["cells"][-1][0], "Z")

    def test_reject_truncated_frame(self):
        with self.assertRaises(ValueError):
            decode(run("ratty", b"abc")[1][:-1])

    def test_throughput_with_history_eviction(self):
        record = sample(b"X\r\n" * 1026, 64, 1, history=1000)
        self.assertEqual(record["retained_rows"], 523)

    def test_height_at_capacity(self):
        lines = b"".join(f"{i:04d}\r\n".encode() for i in range(1025))
        with session("ratty", 1000) as a, session("ghostty", 1000) as b:
            for step, rows, kept in [(lines, 26, 1000), ((96, 16), 16, 532),
                                     ((96, 40), 40, 508), ((96, 26), 26, 522)]:
                frame = a(step)[2]
                self.assertEqual(frame, b(step)[2])
                self.assertEqual(decode(frame, rows=rows)["history"], kept)

    def test_background_rows_during_resize(self):
        from geometry import compare_steps

        for mode in (b"", b"\x1b[?1049h", b"\x1b[?7l"):
            for fill in (b"\x1b[41m\x1b[K", b"\x1b[44m\x1b[2K ", b"\x1b[43m\x1b[J",
                         b"\x1b[43m\x1b[J\x1b[7G  "):
                for size in ((8, 3), (6, 3), (10, 3), (6, 5), (10, 5), (8, 4)):
                    data = mode + b"1\r\n2\r\n3\r\n" + fill + b"\x1b[H"
                    for history in (0, 1000):
                        with self.subTest(mode=mode, fill=fill, size=size, history=history):
                            self.assertEqual(compare_steps([(8, 5), data, size], history,
                                                           (1, 16384), bulk=True), {})

    def test_resize_workloads_match_and_exclude_warmup(self):
        for name, data, sizes in resize_bench.workloads():
            with self.subTest(name=name):
                record = resize_bench.measure(data, sizes, 1, restart=name == "full")
                for engine in ENGINES:
                    self.assertEqual(len(record["ns"][engine]), len(sizes))
                    self.assertGreater(record["median_us"][engine], 0)

    def test_probe_timing_and_memory(self):
        record = sample(b"abc\r\n" * 2048, 7, 2)
        for key in ENGINES:
            self.assertEqual(len(record["ns"][key]), 2)
            self.assertGreater(record["median_mib_s"][key], 0)
        self.assertEqual(measure_memory(2)["varied"]["history"], 575)


if __name__ == "__main__":
    unittest.main()
