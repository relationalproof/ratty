"""Swap the terminal engine at the probe boundary and resume each native snapshot."""
import unittest

from probes import session


class Migration(unittest.TestCase):
    def test_streaming_restore(self):
        with session("ratty", 128) as a, session("ghostty", 128) as b:
            for step in [(11, 3), b"line\r\n" * 80, b"split\x1b[38;2;", b"7;8;9mX", (8, 5)]:
                frame = a(step)[2]
                self.assertEqual(frame, b(step)[2])
                self.assertEqual(frame[4:], b(b"W", host_input=True)[2])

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
