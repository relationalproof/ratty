import unittest
from ratty import Terminal, pty_replies


class Sessions(unittest.TestCase):
    def test_deferred_kitty_pixels(self):
        with Terminal(8, 3) as term:
            term.image_limit(4096)
            term.feed(b"\x1b_Ga=T,i=7,s=1,v=1;/wAA/w==\x1b\\")
            self.assertEqual(term.paint(1, 1), bytes(4))
            checkpoint = term.snapshot(65536)
        with Terminal.restore(checkpoint) as term:
            self.assertEqual(term.repaint(1, 1).pixels, bytes(4))
            term.resize(8, 3, 8, 16)
            self.assertEqual(term.repaint(1, 1).pixels, b"\xff\0\0\xff")
            self.assertFalse(term.repaint(1, 1).damage)
            term.feed(b"X")
            self.assertEqual(term.text(), "X\n\n")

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

    def test_full_abi(self):
        with Terminal(8, 2, 2) as t:
            self.assertEqual(t.dirty_rows(), [0, 1])
            self.assertEqual(t.dirty_rows(), [])
            t.feed("A\r\n\x1b[31m界\r\nB".encode())
            self.assertEqual(t.state().history, 1)
            self.assertEqual(t.cell(0, -1).text, "A")
            cell = t.cell(0, 0)
            self.assertEqual((cell.text, cell.kind, cell.fg), ("界", 2, 1))
            self.assertEqual(t.cell(1, 0).kind, 3)
            with self.assertRaises(ValueError):
                t.cell(0, -(2**32))
            t.resize(10, 4)
            t.feed(b"\x1b[?1;1004;1000;1006;2004h")
            self.assertEqual(t.focus(True), b"\x1b[I")
            self.assertTrue(t.paste_check(b"\x1b[201~"))
            self.assertEqual(t.paste(b"a\nb"), b"\x1b[200~a\nb\x1b[201~")
            self.assertEqual(t.key(78), b"\x1bOA")
            self.assertEqual(t.mouse(0, 1, 0, True, 8, 16), b"\x1b[<0;2;2M")
            t.image_limit(4096)
            t.feed(b"\x1b[H\x1b_Ga=T,i=7,f=24,s=1,v=1,c=1,r=1,C=1;/wAA\x1b\\")
            self.assertEqual(t.state().decoded_bytes, 4)
            self.assertFalse(t.tick(100))
            frame = t.repaint(80, 64)
            self.assertEqual(frame.pixels, t.paint(80, 64))
            self.assertEqual(t.repaint(80, 64).damage, ())
            t.drop_surface()
            self.assertEqual(t.repaint(80, 64).damage, ((0, 0, 80, 64),))
        self.assertEqual(frame.pixels[:4], b"\xff\0\0\xff")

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
