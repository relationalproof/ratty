"""Sanity checks for the harness and both optimized binaries."""
import unittest

from measure import measure_memory, sample
from probes import ENGINES, decode, differences, run
from verify import compare, trace_info


class TestProbes(unittest.TestCase):
    def test_color_flags_and_replies(self):
        data = b"\x1b[1;3;4:3;58;2;3;4;5mA\x1b[6n\x07\x1b[5n"
        self.assertEqual(compare(data), {})
        for engine in ENGINES:
            state = decode(run(engine, data)[1])
            self.assertEqual(state["cells"][0], ("A", 0, 256, 256, 0x01030405, 13, 3))
            self.assertEqual(state["events"], b"P\x06\0\0\0\x1b[1;2RBP\x04\0\0\0\x1b[0n")
            self.assertEqual(trace_info(state["events"]), dict(replies=2, reply_bytes=10))

    def test_distinguish_equal_length_outputs(self):
        def view(data):
            return decode(run("ratty", data)[1])
        left, right = view(b"\x1b[1mX"), view(b"\x1b[3mX")
        self.assertEqual(set(differences(left, right)), {"flags"})
        left["events"], right["events"] = b"B", b"C"
        self.assertIn("events", differences(left, right))

    def test_reject_truncated_frame(self):
        with self.assertRaises(ValueError):
            decode(run("ratty", b"abc")[1][:-1])

    def test_probe_timing_and_memory(self):
        record = sample(b"abc\r\n" * 2048, 7, 2)
        for key in ENGINES:
            self.assertEqual(len(record["ns"][key]), 2)
            self.assertGreater(record["median_mib_s"][key], 0)
        self.assertEqual(measure_memory(2)["varied"]["history"], 575)


if __name__ == "__main__":
    unittest.main()
