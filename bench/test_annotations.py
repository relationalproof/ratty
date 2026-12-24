"""Compare clipboard callbacks, cell annotations, selections, and search."""
import struct
import unittest

from input_check import mouse
from probes import decode, session


class Annotations(unittest.TestCase):
    def test_reset_mouse_tracking(self):
        with session("ratty") as a, session("ghostty") as b:
            for command in [(8, 4), b"\x1b[?1003h\x1b[?1006h"]:
                self.assertEqual(a(command)[2], b(command)[2])
            motion = mouse(2, 0, 12, 47)
            results = []
            for request in [mouse(0, 1, 0, 0), motion, motion, b"m", motion]:
                reply = a(request, host_input=True)[2]
                self.assertEqual(reply, b(request, host_input=True)[2])
                results.append(reply)
            self.assertTrue(results[1])
            self.assertEqual(results[2:], [b"", b"", results[1]])

    def test_kitty_clipboard(self):
        sequences = [
            ["type=read:id=7;dGV4dC9wbGFpbg=="],
            ["type=read:loc=primary;LiB0ZXh0L3BsYWlu"],
            ["type=read:id=x*;Lg=="],
            ["type=read;YQ=="],
            ["type=write:id=x", "type=wdata"],
            ["type=write:id=7:loc=primary", "type=wdata:mime=YQ==;Y",
             "type=wdata:mime=YQ==;Q==", "type=walias:mime=YQ==;Yg==", "type=wdata"],
            ["type=write:id=z", "type=wdata:mime=YQ==;!", "type=wdata"],
            ["type=write", "type=wdata:mime=YQ==;Y", "type=wdata"],
            ["type=write", "type=wdata:mime=YQ==;YQ==", "type=write:id=y", "type=wdata"],
            ["type=wdata", "type=read;!", "type=unsupported"],
        ]
        for end in (b"\x07", b"\x1b\\"):
            for chunk in (1, 7, 16384):
                with session("ratty", chunk=chunk) as a, session("ghostty", chunk=chunk) as b:
                    for sequence in sequences:
                        for op in sequence:
                            command = b"\x1b]5522;" + op.encode() + end
                            self.assertTrue(a(command)[2] == b(command)[2], (sequence, op, end, chunk))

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

    def test_tracked_selection(self):
        with session("ratty", 1000) as a, session("ghostty", 1000) as b:
            def check(request, expected):
                for engine in (a, b):
                    self.assertEqual(engine(request, host_input=True)[2],
                                     struct.pack("<4I", *expected), (request, expected))

            for command in [(8, 3), "ab界efghijkl\r\nmore".encode()]:
                self.assertEqual(a(command)[2], b(command)[2])
            check(bytes([97, 2, 0, 3, 1]), (2, 0, 3, 1))
            for command, points in [(b"\r\nnext", (2, 0, 3, 1)),
                                    ((6, 3), (2, 0, 5, 1)),
                                    ((12, 3), (2, 0, 11, 0))]:
                self.assertEqual(a(command)[2], b(command)[2])
                check(b"a", points)
            check(bytes([97, 3, 2, 0, 1]), (3, 2, 0, 1))
            self.assertEqual(a(b"\r\nlast")[2], b(b"\r\nlast")[2])
            check(b"a", (3, 2, 0, 1))

    def test_word_selection(self):
        with session("ratty", 1000) as a, session("ghostty", 1000) as b:
            for op in [(6, 3), "abcde界e\u0301/xy\r\n  $:[]".encode(),
                       b"\r\nword\r\n\r\nend", (9, 3), (4, 3), b"\x1b[?1049hX Y"]:
                if isinstance(op, tuple):
                    cols = op[0]
                frame = a(op)[2]
                self.assertEqual(frame, b(op)[2])
                rows = 3 + decode(frame, cols=cols, rows=3)["history"]
                for y in range(rows):
                    for x in range(cols):
                        for end in [b"", bytes([0, 0]), bytes([cols - 1, rows - 1])]:
                            request = b"w" + bytes([x, y]) + end
                            self.assertEqual(a(request, host_input=True)[2],
                                             b(request, host_input=True)[2], (op, request))

    def test_repeated_clicks(self):
        with session("ratty") as a, session("ghostty") as b:
            for op in [(12, 3), "cmd path/to/file\r\n  界x y".encode()]:
                self.assertEqual(a(op)[2], b(op)[2])
            for x, y in [(0, 0), (4, 0), (1, 1), (2, 2), (3, 2), (5, 2)]:
                cell = bytes([x, y])
                for clicks, tag in [(2, b"w"), (3, b"A")]:
                    expected = a(tag + cell, host_input=True)[2]
                    self.assertTrue(expected)
                    self.assertEqual(b(b"g" + cell + bytes([clicks]), host_input=True)[2],
                                     expected, (x, y, clicks))

    def test_logical_selection(self):
        with session("ratty", 1000) as a, session("ghostty", 1000) as b:
            cols = 8
            for command in [(8, 3), b"    ", " abc界e\u0301f  \r\n".encode(),
                            "   \r\nxyz\r\n  界".encode(), (5, 3), (10, 3),
                            b"\x1b[?1049h  abc", b"\x1b[?1049l", b"\x1bc"]:
                if isinstance(command, tuple):
                    cols = command[0]
                frame = a(command)[2]
                self.assertTrue(frame == b(command)[2], command)
                rows = decode(frame, cols=cols, rows=3)["history"] + 3
                requests = [b"A"] + [bytes([65, x, y]) for y in range(rows) for x in range(cols)]
                for request in requests:
                    self.assertEqual(a(request, host_input=True)[2],
                                     b(request, host_input=True)[2], (command, request))

    def test_selection_geometry(self):
        with session("ratty", 1000) as a, session("ghostty", 1000) as b:
            for op in [(8, 4), b"old\r\n" * 6 + b"tail"]:
                self.assertTrue(a(op)[2] == b(op)[2])
            # Every drag direction, equal endpoints, and both output orders.
            points = [(x, y) for x in (1, 6) for y in (0, 3)]
            for start in points:
                for end in points:
                    for rect in (0, 1):
                        for reverse in (0, 1):
                            for y in range(4):
                                for x in range(8):
                                    request = bytes([79, *start, *end, rect, x, y, reverse])
                                    self.assertEqual(a(request, host_input=True)[2],
                                                     b(request, host_input=True)[2], request)

    def test_search(self):
        with session("ratty", 1000) as a, session("ghostty", 1000) as b:
            for op in [(8, 3), "Abc界defg\r\nhello\r\nxyz\r\naaaa".encode()]:
                self.assertTrue(a(op)[2] == b(op)[2])
            for command in [b"\x1b[0m", b"\r\nABCdefghij" * 12, (5, 4), (10, 3),
                            b"\x1b[?1049haAa", b"\x1b[?1049l"]:
                self.assertTrue(a(command)[2] == b(command)[2], command)
                for query in ["abc", "界", "界d", "fg", "aa", "xyz\na", "hello", "no", "A", "hij"]:
                    for code in [b"S", b"H"]:
                        request = code + query.encode()
                        self.assertEqual(a(request, host_input=True)[2],
                                         b(request, host_input=True)[2], (command, request))

    def test_styled_wrap(self):
        self.compare([(12, 3), b"normal\x1b[31;1mcolored\x1b[0mplain", b"\x1b[2J"])

    def test_links(self):
        self.compare(["\x1b]8;id=k;https://example.org/a;b\x1b\\界ab\x1b]8;;\x07!".encode(),
                      b"\x1b[3GZ", b"\x1b[4G\x1b[@", (12, 4), b"\x1b[2J"])

    def test_prompts(self):
        self.compare([b"old", b"\x1b]133;A\x07$ ", b"\x1b]133;B\x1b\\ls", b"\r\n\x1b]133;C\x07out",
                      b"\x1b]133;D;0\x07", b"\x1b]133;N\x07$\x1b]133;I\x07id"])


if __name__ == "__main__":
    unittest.main()
