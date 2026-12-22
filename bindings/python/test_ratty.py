import unittest
from ratty import Terminal, pty_replies


class Sessions(unittest.TestCase):
    def test_resume(self):
        with Terminal(8, 2) as term:
            self.assertEqual(term.feed(b"ab\x1b[6n\xe7"), 7)
            saved = term.snapshot(65536)
            with self.assertRaises(ValueError):
                term.snapshot(1)
        term.close()
        with self.assertRaises(ValueError):
            term.text()
        with Terminal.restore(saved) as resumed:
            resumed.feed(b"\x95\x8c")
            self.assertEqual(resumed.text(), "ab界\n")
            self.assertEqual(list(pty_replies(resumed.events())), [b"\x1b[1;3R"])
            resumed.resize(12, 3)
            self.assertEqual(resumed.text(), "ab界\n\n")
            self.assertEqual(resumed.feed(b"\a" * 300), 256)
            self.assertEqual(resumed.events(), bytes(256))

    def test_errors(self):
        for cols in (0, -1, 65537):
            with self.assertRaises(ValueError):
                Terminal(cols, 1)
        with self.assertRaises(ValueError):
            Terminal.restore(b"")
        for data in (b"\x06\x01", b"\xff", b"\x06\x01\0\0\0"):
            with self.assertRaises(ValueError):
                list(pty_replies(data))


if __name__ == "__main__":
    unittest.main()
