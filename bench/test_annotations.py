"""Compare clipboard callbacks, cell annotations, selections, and search."""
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

    def test_clipboard(self):
        for end in [b"\x07", b"\x1b\\"]:
            with session("ratty", chunk=1) as a, session("ghostty", chunk=1) as b:
                for selector in [b"", b"c", b"p", b"s", b"0", b"cp"]:
                    for data in [b"?", b"", b"aGk=", b"aGk", b"5Lit5paH"]:
                        command = b"\x1b]52;" + selector + b";" + data + end
                        self.assertTrue(a(command)[2] == b(command)[2], command)

    def test_selection(self):
        with session("ratty") as a, session("ghostty") as b:
            for op in [(8, 5), "Abc界defg\r\nhello\r\nxyz".encode()]:
                self.assertTrue(a(op)[2] == b(op)[2])
            for x, y, x2, y2 in [(0, 0, 4, 0), (4, 0, 5, 0), (0, 0, 0, 1),
                                  (0, 2, 2, 3), (2, 3, 0, 2), (1, 2, 7, 3)]:
                for rect in [0, 1]:
                    request = bytes([84, x, y, x2, y2, rect])
                    self.assertEqual(a(request, host_input=True)[2], b(request, host_input=True)[2], request)

    def test_search(self):
        with session("ratty", 1000) as a, session("ghostty", 1000) as b:
            for op in [(8, 3), "Abc界defg\r\nhello\r\nxyz\r\naaaa".encode()]:
                self.assertTrue(a(op)[2] == b(op)[2])
            for query in ["abc", "界", "界d", "fg", "aa", "xyz\na", "hello", "no", "A"]:
                request = b"S" + query.encode()
                self.assertEqual(a(request, host_input=True)[2], b(request, host_input=True)[2], query)

    def test_links(self):
        self.compare(["\x1b]8;id=k;https://example.org/a;b\x1b\\界ab\x1b]8;;\x07!".encode(),
                      b"\x1b[3GZ", b"\x1b[4G\x1b[@", (12, 4), b"\x1b[2J"])

    def test_prompts(self):
        self.compare([b"old", b"\x1b]133;A\x07$ ", b"\x1b]133;B\x1b\\ls", b"\r\n\x1b]133;C\x07out",
                      b"\x1b]133;D;0\x07", b"\x1b]133;N\x07$\x1b]133;I\x07id"])


if __name__ == "__main__":
    unittest.main()
