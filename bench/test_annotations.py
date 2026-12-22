"""Check public grid references after OSC 8 and OSC 133 sequences."""
import unittest

from probes import session


class Annotations(unittest.TestCase):
    def compare(self, steps):
        for chunk in (1, 7, 16384):
            with session("ratty", chunk=chunk) as a, session("ghostty", chunk=chunk) as b:
                for command in steps:
                    self.assertTrue(a(command)[2] == b(command)[2], command)
                    for y in range(3):
                        for x in range(12):
                            request = bytes([76, x, y])
                            self.assertEqual(a(request, host_input=True)[2], b(request, host_input=True)[2],
                                             (command, x, y, chunk))

    def test_links(self):
        self.compare(["\x1b]8;id=k;https://example.org/a;b\x1b\\界ab\x1b]8;;\x07!".encode(),
                      b"\x1b[3GZ", b"\x1b[4G\x1b[@", (12, 4), b"\x1b[2J"])

    def test_prompts(self):
        self.compare([b"old", b"\x1b]133;A\x07$ ", b"\x1b]133;B\x1b\\ls", b"\r\n\x1b]133;C\x07out",
                      b"\x1b]133;D;0\x07", b"\x1b]133;N\x07$\x1b]133;I\x07id"])


if __name__ == "__main__":
    unittest.main()
