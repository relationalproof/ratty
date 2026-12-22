"""Exercise the feedback path with a raw slave and a real interactive editor."""
from contextlib import contextmanager
import os
import pty
import select
import termios
import tty
import unittest
from unittest.mock import patch

from input_check import key, mouse
from negotiation import host
from nvim_capture import editor
from probes import ENGINES, read_exact, replies, session


@contextmanager
def raw_pair():
    master, slave = pty.openpty()
    try:
        tty.setraw(slave)
        yield master, slave
    finally:
        os.close(slave)
        os.close(master)


class TestNegotiation(unittest.TestCase):
    def test_event_framing(self):
        for bad in (b"?", b"P", b"P\x01\0\0\0", b"S" + bytes(24), b"P" + bytes(4) + b"T"):
            with self.assertRaises(ValueError):
                replies(bad)
        self.assertEqual(replies(b"BHRS" + bytes(25) + b"P\x01\0\0\0x"), [b"x"])

    def test_limits(self):
        with raw_pair() as (master, slave):
            with host("ratty", master) as terminal:
                with self.assertRaises(TimeoutError):
                    terminal.pump(timeout=0.02)
                with self.assertRaises(ValueError):
                    terminal.pump(resize=(65536, 26))
                os.write(slave, b"\x1b[5n")
                with self.assertRaises(ValueError):
                    terminal.pump(limit=5)
            self.assertTrue(os.get_blocking(master))

    def test_raw_slave(self):
        for engine in ENGINES:
            with self.subTest(engine=engine), raw_pair() as (master, slave), host(engine, master) as t:
                def check(expected, data=None, resize=None):
                    if data:
                        self.assertEqual(os.write(slave, data), len(data))
                    result = t.pump(resize=resize, quiet=0.015)
                    self.assertEqual(result.output, data or b"")
                    self.assertEqual(result.replies, expected)
                    actual = bytearray()
                    while len(actual) < len(expected):
                        self.assertTrue(select.select([slave], [], [], 1)[0])
                        actual.extend(os.read(slave, 4096))
                    self.assertEqual(actual, expected)
                    self.assertFalse(select.select([slave], [], [], 0)[0])

                check(b"", resize=(96, 26))
                check(b"", b"\x07\x1b]2;host only\x07\x1b]7501;state=idle\x07\x1b[?204")
                check(b"\x1b[48;26;96;546;960t\x1b[?2048;1$y\x1b[?0u\x1b[1;1R"
                      b"\x1b[0n\x1b[?62;22c\x1b]7501;?:states=idle,working,done,blocked,error"
                      b":kinds=permission,question,auth\x07",
                      b"8h\x1b[?2048$p\x1b[?u\x1b[6n\x1b[5n\x1b[c\x1b]7501;?\x07")
                check(b"\x1b[48;20;72;360;648t", resize=(72, 20, 9, 18))
                self.assertEqual(termios.tcgetwinsize(slave), (20, 72))
                check(b"\x1b[4;360;648t\x1b[6;18;9t\x1b[8;20;72t\x1bP1$r0m\x1b\\",
                      b"\x1b[14t\x1b[16t\x1b[18t\x1bP$qm\x1b")
                check(b"\x1bP1+r5463\x1b\\", b"\\\x1bP+q5463\x1b\\\x1b[?2048l")
                check(b"", resize=(80, 24))
                write = os.write

                def short_write(fd, data):
                    return write(fd, data[:3] if fd == master else data)

                with patch("os.write", short_write):
                    check(b"\x1b[0n" * 64, b"\x1b[5n" * 64)

    def test_host_input_on_raw_slave(self):
        for engine in ENGINES:
            with self.subTest(engine=engine), raw_pair() as (master, slave), host(engine, master) as t:
                os.write(slave, b"\x1b[?1003;1004;1006;2004h\x1b[>31u")
                t.pump(resize=(96, 26), quiet=0.02)
                payload = t.encode(b"F\x01", mouse(0, 1, 15, 42), mouse(2, 1, 16, 43, held=True),
                                   mouse(1, 1, 15, 42), key(20, text="a", base=97),
                                   b"Pline\nnext", b"F\x00")
                expected = (b"\x1b[I\x1b[<0;2;3M\x1b[<0;2;3m\x1b[97;;97u"
                            b"\x1b[200~line\nnext\x1b[201~\x1b[O")
                self.assertEqual(payload, expected)
                self.assertEqual(os.write(master, payload), len(payload))
                with os.fdopen(slave, "rb", closefd=False) as reader:
                    self.assertEqual(read_exact(reader, len(expected)), expected)

    def test_neovim_round_trip(self):
        command = "call setline(1, map(range(1, 120), 'printf(\"Row %03d\", v:val)'))"
        for engine in ENGINES:
            peer = "ghostty" if engine == "ratty" else "ratty"
            with editor(command) as master, host(engine, master) as t, session(peer) as shadow:
                # Independent Neovim launches can interleave synchronized
                # redraws and queries differently. Compare the exact bytes of
                # every frame from one stream and send each reply only once.
                send = t.exchange

                def checked(block):
                    result = send(block)
                    self.assertTrue(result[2] == shadow(block)[2],
                                    (engine, block if isinstance(block, tuple) else block[:100]))
                    return result

                t.exchange = checked
                frames = [t.pump(), t.pump(b"12G0iRatty \x1b"), t.pump(b"90Gzz"),
                          t.pump(resize=(78, 20)), t.pump(resize=(103, 32))]
                self.assertIn(b"\x1b[?62;22c", frames[0].replies)
                self.assertIn(b"\x1bP1+r4D73=", frames[0].replies)
                self.assertEqual(frames[3].replies, b"\x1b[48;20;78;420;780t")
                self.assertEqual(frames[4].replies, b"\x1b[48;32;103;672;1030t")
                for item, target in zip(frames, ["Row 001", "Ratty Row 012"] + ["Row 090"] * 3):
                    self.assertTrue(item.output)
                    self.assertIn(target, "".join(cell[0] for cell in item.frame["cells"]))


if __name__ == "__main__":
    unittest.main()
