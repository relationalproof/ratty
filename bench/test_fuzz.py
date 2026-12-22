"""Exercise deterministic generation, differential comparison, and failure replay."""
from contextlib import redirect_stdout
from hashlib import sha256
from io import StringIO
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import fuzz
import endurance


class TestFuzz(unittest.TestCase):
    def test_shards_cover_each_index_once(self):
        for count in (1, 2, 31, 100):
            for workers in range(1, min(count, 12) + 1):
                ranges = endurance.partitions(count, workers)
                self.assertEqual([i for a, b in ranges for i in range(a, b)], list(range(count)))
        for invalid in ((0, 1), (3, 0), (3, 4), (100, 65)):
            with self.assertRaises(ValueError):
                endurance.partitions(*invalid)

    def test_restart_drops_pending_input_history_and_screen(self):
        from probes import session
        for name in ("ratty", "ghostty"):
            with session(name, 1000) as once, session(name, 0, chunk=1) as fresh:
                once((5, 2))
                once(b"a\r\nb\r\nc\x1b[?1049h\x1b[?2004h\xe7")
                for args in ((-1, 1), (1001, 1), (0, 0), (0, 65537)):
                    with self.assertRaises(ValueError):
                        once.restart(*args)
                once.restart(0, 1)
                for data in (b"abc", (3, 2), b"a\r\nb\r\nc", b"\x1b[?2004$p"):
                    self.assertTrue(once(data)[2] == fresh(data)[2])

    def test_golden_inputs_and_direct_index(self):
        cases = [fuzz.encode(fuzz.generate(7501, i)[2]) for i in range(8)]
        digest = sha256(json.dumps(cases, sort_keys=True).encode()).hexdigest()
        self.assertEqual(digest, "d349f1e565e856414e6892bb154ac49070c924c1572f5bc180e15e814c4b0175")
        self.assertEqual(cases[5], fuzz.encode(fuzz.generate(7501, 5)[2]))
        self.assertNotEqual(cases[5], fuzz.encode(fuzz.generate(7502, 5)[2]))

    def test_interactive_sequences_round_trip_and_match(self):
        cases = []
        for index in range(8):
            history, chunk, steps = fuzz.interactive(7501, index)
            cases.append(fuzz.encode(steps))
            record = dict(version=2, history=history, chunk=chunk, steps=cases[-1])
            self.assertEqual(fuzz.decode(record), (history, chunk, steps))
            self.assertEqual(fuzz.compare(history, chunk, steps), {})
        digest = sha256(json.dumps(cases, sort_keys=True).encode()).hexdigest()
        self.assertEqual(digest, "a5ba86f005a6d9877a07d6b1cc94f6a3d35b20b94b47faccf2f60dc35f732745")

    def test_reduce_and_validate_host_input(self):
        event = fuzz.HostInput(b"F\x01")
        failure = dict(step=2, differences={"input": ["", "1b5b49"]})
        steps = [b"noise", b"mode", event, b"skip"]
        reduced = fuzz.minimize(steps, failure, lambda ops: failure if event in ops else {})
        self.assertEqual(reduced, [event])
        for raw in (b"", b"F", b"F\x02", b"L", b"K", b"K" + b"\xff" * 12,
                    b"M", b"M\x03" + bytes(11), b"P" * 4097):
            with self.assertRaises(ValueError):
                fuzz.decode(dict(version=2, history=0, chunk=1, steps=[{"input": raw.hex()}]))

    def test_every_byte_migration_against_uninterrupted_reference(self):
        from geometry import compare_steps

        for stream in ["\x1b]8;id=p;https://example.org\x1b\\界é❤️\x1b]8;;\x07",
                       "\x1b[?1049h\x1b[>15u\x1b[?u\x1b[6n\x1b[?1049l",
                       "\x1b[1;38;2;1;2;3m🧑🏽‍🚀\x1b[0m\x1bP$qm\x1b\\",
                       "\x1b]133;A\x07$ \x1b]133;B\x07ls\r\n\x1b]133;C\x07result"]:
            ops = [(9, 3), stream.encode(), (5, 4), b"\x1b[6n"]
            self.assertEqual(compare_steps(ops, chunks=(1,), restore=True), {})

    def test_replay_limits(self):
        for op in ({"write": ""}, {"write": "xx"}, {"resize": [10, 0]},
                   {"resize": [65536, 4]}, {"resize": [1, 1], "write": "61"}, {}):
            with self.assertRaises(ValueError):
                fuzz.decode(dict(version=1, chunk=1, history=0, steps=[op]))

    def test_failure_files_preserve_bounds_and_signature(self):
        steps = [b"noise", (8, 3), b"abX", b"Ycd", b"unused"]

        def oracle(history, chunk, ops):
            self.assertEqual((history, chunk), (1, 7))
            data = b"".join(op for op in ops if isinstance(op, bytes))
            if (8, 3) in ops and b"XY" in data:
                return dict(step=ops.index(next(op for op in ops if b"Y" in op)), differences={"wraps": True})
            return dict(step=0, differences={"cursor": True}) if b"X" in data else {}

        with TemporaryDirectory() as tmp, redirect_stdout(StringIO()):
            output = Path(tmp)
            with patch.object(fuzz, "generate", return_value=(1, 7, steps)):
                self.assertFalse(fuzz.run_case(12, 34, output, oracle))
            for name, expected in [("original", steps), ("minimized", [(8, 3), b"X", b"Y"])]:
                record = json.loads((output / f"{name}.json").read_text())
                self.assertEqual(fuzz.decode(record), (1, 7, expected))
                self.assertEqual(oracle(*fuzz.decode(record)), record["failure"])
                self.assertEqual((record["seed"], record["case"]), (12, 34))

    def test_preserve_utf8_and_bound_attempts(self):
        failure = dict(step=0, differences={"text": True})
        calls = []

        def check(ops):
            calls.append(ops)
            return failure if b"X" in ops[0] else {}

        self.assertEqual(fuzz.minimize(["文X文".encode()], failure, check), [b"X"])
        for ops in calls:
            ops[0].decode()
        calls.clear()
        fuzz.minimize([b"abcX"], failure, check, budget=1)
        self.assertEqual(len(calls), 1)

    def test_probe_errors_fail_closed(self):
        with patch.object(fuzz, "compare_steps", side_effect=EOFError("missing frame")):
            self.assertIn("EOFError", fuzz.compare(0, 1, [b"X"])["differences"])

    def test_regressions_on_both_probes(self):
        for seed, cases in [(7501, [817, 2225, 2405, 2962, 4025]), (20261221, [773, 1069, 1517])]:
            for index in cases:
                with self.subTest(seed=seed, index=index):
                    self.assertEqual(fuzz.compare(*fuzz.generate(seed, index)), {})


if __name__ == "__main__":
    unittest.main()
