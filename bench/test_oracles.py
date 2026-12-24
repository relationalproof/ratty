"""Compare terminal behavior with independent libghostty-vt helpers."""
import struct
import unittest

from probes import decode, session


def event(tag, payload):
    return tag + struct.pack("<I", len(payload)) + payload


class Oracles(unittest.TestCase):
    def test_reports(self):
        with session("ratty") as a, session("ghostty") as b:
            for cols, rows, w, h in [(8, 3, 8, 16), (73, 14, 12, 20)]:
                dims = (cols, rows, w, h)
                self.assertEqual(a(dims)[2], b(dims)[2])
                for op, style in [(14, 1), (16, 2), (18, 3), (None, 0)]:
                    raw = b"\x1b[?2048h" if op is None else f"\x1b[{op}t".encode()
                    frame = a(raw)[2]
                    self.assertEqual(frame, b(raw)[2])
                    encoded = b(bytes([122, style]), host_input=True)[2]
                    self.assertTrue(encoded)
                    self.assertEqual(decode(frame, cols=cols, rows=rows)["events"], event(b"P", encoded))
                self.assertEqual(a(b"\x1b[?2048l")[2], b(b"\x1b[?2048l")[2])

    def test_modes(self):
        with session("ratty") as a, session("ghostty") as b:
            for ansi, mode in [(True, 4), (False, 25), (False, 1004), (False, 2004)]:
                prefix = b"\x1b[" + (b"" if ansi else b"?") + str(mode).encode()
                for toggle, state in [(b"h", 1), (b"l", 2)]:
                    raw = prefix + toggle + prefix + b"$p"
                    frame = a(raw)[2]
                    self.assertEqual(frame, b(raw)[2])
                    encoded = b(struct.pack("<cHBB", b"q", mode, ansi, state), host_input=True)[2]
                    self.assertEqual(decode(frame)["events"], event(b"P", encoded))

    def test_reset(self):
        with session("ratty", 1000) as a, session("ghostty", 1000) as b:
            for raw in [(8, 3), b"abc\r\n" * 6, b"\x1b[?2004h\x1b[31mred"]:
                self.assertEqual(a(raw)[2], b(raw)[2])
            a(b"\x1bc")
            b(b"r", host_input=True)
            self.assertEqual(a(b"new\x1b[?2004$p")[2], b(b"new\x1b[?2004$p")[2])


if __name__ == "__main__":
    unittest.main()
