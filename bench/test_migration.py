"""Swap the terminal engine at the probe boundary and resume each native snapshot."""
import unittest

from probes import decode, session


class Migration(unittest.TestCase):
    def test_streaming_restore(self):
        with session("ratty", 128) as a, session("ghostty", 128) as b:
            for step in [(11, 3), b"line\r\n" * 80, b"split\x1b[38;2;", b"7;8;9mX", (8, 5)]:
                frame = a(step)[2]
                self.assertEqual(frame, b(step)[2])
                self.assertEqual(frame[4:], b(b"W", host_input=True)[2])

    def test_restore_after_backward_tab(self):
        from behavior import CHUNKS, cases, observe

        steps = next(s for _, name, s in cases() if name == "restore-tab-wrap")
        for chunk in CHUNKS:
            with (self.subTest(chunk=chunk), session("ratty", 128, chunk=chunk) as a,
                  session("ghostty", 128, chunk=chunk) as b,
                  session("ratty", 128, chunk=chunk) as live_a,
                  session("ghostty", 128, chunk=chunk) as live_b):
                b(b"J", host_input=True)
                for step in steps[:4]:
                    frame = observe(live_a, step)
                    for engine in (a, b, live_b):
                        self.assertEqual(frame, observe(engine, step))
                restored = observe(a, steps[4])
                self.assertEqual(frame[4:], restored)
                self.assertEqual(decode(frame, cols=18, rows=3)["pending"], 1)
                # The reference snapshot normalizes only the pending flag.
                normalized = bytearray(restored)
                normalized[5] = 0
                self.assertEqual(observe(b, steps[4]), normalized)
                frame = observe(a, steps[5])
                for engine in (live_a, live_b):
                    self.assertEqual(frame, observe(engine, steps[5]))
                other = observe(b, steps[5])
                self.assertEqual(decode(frame, cols=18, rows=3)["cursor"], (1, 1, 1))
                self.assertEqual(decode(other, cols=18, rows=3)["cursor"], (17, 0, 1))

    def test_wrap_policies_against_uninterrupted_sessions(self):
        from behavior import CHUNKS, Host, LIVE_WRAP_DIFFERENCES, cases, observe

        for _, name, steps in cases():
            if name not in LIVE_WRAP_DIFFERENCES:
                continue
            for chunk in CHUNKS:
                with (self.subTest(case=name, chunk=chunk),
                      session("ratty", 128, chunk=chunk) as live_a,
                      session("ghostty", 128, chunk=chunk) as live_b,
                      session("ratty", 128, chunk=chunk) as default,
                      session("ratty", 128, chunk=chunk) as optional,
                      session("ghostty", 128, chunk=chunk) as reference):
                    reference(b"J", host_input=True)
                    for i, step in enumerate(steps, 1):
                        restored = observe(default, step)
                        if step == Host(b"V"):
                            request = Host(b"V\1")
                        else:
                            request = step
                            self.assertEqual(observe(live_a, step), restored)
                            self.assertEqual(observe(live_b, step), restored)
                        expected = observe(reference, step)
                        self.assertEqual(observe(optional, request), expected)
                        self.assertEqual(restored != expected, i in LIVE_WRAP_DIFFERENCES[name])

    def test_resume(self):
        for prefix, suffix in [
            (b"ab\xe7", b"\x95\x8c"),
            (b"ab\x1b[3", b"1mred"),
            (b"\x1b]2;split", b" title\x07"),
            (b"\x1b[?1049halt", b"\x1b[?1049lmain"),
            (b"\x1b[?25lhidden", b"\x1b[?25h"),
            (b"a\r\nb\r\nc\r\nd\r\ne", b"\r\nf"),
            (b"12345678", b"wrap"),
        ]:
            with (self.subTest(prefix=prefix), session("ratty", 4) as a,
                  session("ghostty", 4) as b, session("ghostty", 4) as control):
                b(b"J", host_input=True)
                for step in [(8, 4), prefix, suffix, b"\x07\x1b[6n", (12, 5), b"\x1b[6n"]:
                    raw = a(step)[2]
                    self.assertEqual(raw, b(step)[2], step)
                    self.assertEqual(raw, control(step)[2], step)
                    if step == prefix or step == suffix:
                        # The preceding frame already drained the events.
                        frame = raw[4 + int.from_bytes(raw[:4], "little"):]
                        for engine in (a, b):
                            self.assertEqual(frame, engine(b"V", host_input=True)[2], step)


if __name__ == "__main__":
    unittest.main()
