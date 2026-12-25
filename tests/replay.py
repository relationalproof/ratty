"""Exercise the public library through a separate Rattle program."""
import json
import os
from pathlib import Path
import random
import struct
import subprocess
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
EXE = os.environ.get("RATTY_REPLAY", ROOT / "bazel-bin/replay/ratty_replay")


def run(data, *args):
    return subprocess.check_output([EXE, *map(str, args)], input=data, timeout=10)


def decode(raw, cols, rows):
    header, body = raw.split(b"\n", 1)
    x, y, visible, pending, history, status, replies = map(int, header.split())
    assert 0 <= x < cols and 0 <= y < rows and pending in (0, 1)
    pos = 0
    cells = []
    for _ in range(cols * rows):
        fg, bg, flags, size = struct.unpack_from("<IIHI", body, pos)
        pos += 14
        cells.append((body[pos:pos + size].decode(), fg, bg, flags))
        pos += size
    assert pos == len(body)
    return (x, y, visible, pending, history, status, replies), cells


class Replay(unittest.TestCase):
    def test_plain_and_usage(self):
        self.assertEqual(run(b"\x1b[32mOK\r\nHi", 4, 2), b"OK\nHi\n")
        self.assertEqual(run(b""), b"\n" * 24)
        for args in (["oops"], [0], [65536], [2, 65536], [2, 2, 0],
                     [2, 2, 65537], [1, 1, 1, 0, 1]):
            with self.assertRaises(subprocess.CalledProcessError) as exc:
                run(b"", *args)
            self.assertEqual(exc.exception.returncode, 2)

    def test_resume_at_every_split(self):
        data = ("a界e\u0301\r\n👩🏾‍💻\x1b[38;5;2mX\x1b[6n\x1b]7501;state=done\x07"
                "\x1b[?1049hALT\x1bP$qm\x1b\\\x1b[?1049l!\x1b]8;;link\x1b\\abc").encode()
        expected = run(data, "--dump", 6, 3, 1, 8)
        for i in range(len(data) + 1):
            frame = run(data[:i], "--snapshot", 6, 3, 1, 8)
            self.assertEqual(frame[13:21], b"RATTYVT\0")
            self.assertEqual(run(frame + data[i:], "--restore", "--dump"), expected, i)
        self.assertEqual(run(frame, "--restore", "--snapshot"), frame)

    def test_version_one_fixture(self):
        prefix = "a界b\r\ncd\x1b[6n\x1b[?1049h\x1b[?69h\x1b[2;4s\x1b[?6h\x1b[32mOK".encode() + b"\xe7"
        image = bytes.fromhex((ROOT / "tests/fixtures/replay-v1.hex").read_text())
        self.assertEqual(run(prefix, "--snapshot", 5, 2, 1, 3), image)
        suffix = b"\x95\x8c\x1b[?1049l!"
        self.assertEqual(run(image + suffix, "--restore", "--dump"),
                         run(prefix + suffix, "--dump", 5, 2, 1, 3))

    def test_displaced_repeat_fixture(self):
        prefix = b"ab\x1b[2;1H\x1b[2"
        checkpoint = run(prefix, "--snapshot", 8, 2, 1, 4)
        self.assertEqual(checkpoint[13:], (ROOT / "tests/fixtures/terminal-v6.bin").read_bytes())
        self.assertEqual(run(checkpoint + b"b", "--restore", "--dump"),
                         run(prefix + b"b", "--dump", 8, 2, 1, 4))

    def test_image_checkpoints(self):
        kitty = b"\x1b_Ga=T,i=7,f=24,s=2,v=1,c=1,r=1,C=1;/wAAAP8A\x1b\\"
        sixel = b"\x1bPq#1;2;0;100;0~\x1b\\"
        args = "--snapshot", 8, 3, 1, 8
        plain = run(kitty, *args)
        self.assertEqual(plain, run(kitty, *args, "--image-limit", 0))
        self.assertEqual(plain[21:23], b"\x01\x00")
        for stream, version in [(kitty, 2), (kitty + sixel, 3)]:
            with self.subTest(version=version):
                image = run(stream, *args, "--image-limit", 4096)
                self.assertEqual(image[21:23], version.to_bytes(2, "little"))
                self.assertIn(bytes.fromhex("ff0000ff00ff00ff"), image)
                self.assertEqual(run(image, "--restore", "--snapshot"), image)
                cut = len(stream) - 4
                partial = run(stream[:cut], *args, "--image-limit", 4096)
                self.assertEqual(run(partial + stream[cut:], "--restore", "--snapshot"), image)

    def test_image_limit_arguments(self):
        for args in [[], ["bad"], [-1], [67108865], [1, "--image-limit", 1], [0, "--restore"]]:
            with self.subTest(args=args), self.assertRaises(subprocess.CalledProcessError) as exc:
                run(b"", "--image-limit", *args)
            self.assertEqual(exc.exception.returncode, 2)
        self.assertEqual(run(b"X", "--image-limit", 67108864, 2, 1), b"X\n")

    def test_hidden_alternate_screen_after_scroll(self):
        prefix = b"\x1b[?47habc\x1b[?47l"
        suffix = b"\x1b[?47h"
        frame = run(prefix, "--snapshot", 1, 2)
        self.assertEqual(run(frame + suffix, "--restore"), b"b\nc\n")
        self.assertEqual(run(prefix + suffix, 1, 2), run(frame + suffix, "--restore"))

    def test_resize_before_resuming_input(self):
        frame = run(b"abcdEF\xe7", "--snapshot", 4, 2)
        args = "--restore", "--resize", 8, 2
        self.assertEqual(run(frame + b"\x95\x8c", *args), "abcdEF界\n\n".encode())
        resized = run(frame, *args, "--snapshot")
        self.assertEqual(run(resized + b"\x95\x8c", "--restore", "--dump"),
                         run(frame + b"\x95\x8c", *args, "--dump"))
        self.assertEqual(run(resized + b"\x95\x8c", "--restore", "--resize", 4, 2),
                         "abcd\nEF界\n".encode())

    def test_resize_reports_at_eof(self):
        frame = run(b"\x1b]7501;state=done\a\x1b[?2048h", "--snapshot", 4, 2)
        args = "--restore", "--resize", 10, 3
        expected = len(b"\x1b[48;3;10;0;0t")
        header, _ = decode(run(frame, *args, "--dump"), 10, 3)
        self.assertEqual(header[5:], (3, expected))
        resized = run(frame, *args, "--snapshot")
        header, _ = decode(run(resized + b"X", "--restore", "--dump"), 10, 3)
        self.assertEqual(header[5:], (3, expected))

    def test_resize_arguments(self):
        frame = run(b"X", "--snapshot", 2, 2)
        for args in [[], [3], [0, 2], [2, 0], [65536, 2], [2, -1], [65535, 65535],
                     [1, 2, "--resize", 3, 4], [1, 2, 3]]:
            with self.subTest(args=args), self.assertRaises(subprocess.CalledProcessError) as exc:
                run(frame, "--restore", "--resize", *args)
            self.assertEqual(exc.exception.returncode, 2)
        with self.assertRaises(subprocess.CalledProcessError) as exc:
            run(b"", "--resize", 8, 2)
        self.assertEqual(exc.exception.returncode, 2)

    def test_bad_images(self):
        frame = run(b"a", "--snapshot", 2, 1)
        for data, args, code in [(b"", [], 1), (frame[:-1], [], 1), (frame, [1], 2),
                                 (frame, ["--snapshot", "--dump"], 2),
                                 (b"\xff" * 4 + bytes(9), [], 2),
                                 (frame[:-1] + bytes([frame[-1] ^ 1]), [], 2)]:
            result = subprocess.run([EXE, "--restore", *map(str, args)], input=data,
                                    capture_output=True, timeout=5)
            self.assertEqual(result.returncode, code)
            self.assertEqual(result.stdout, b"")

    @unittest.skipUnless(sys.platform.startswith("linux"), "Linux device and directory errors")
    def test_io_errors(self):
        # Linux rejects reads from a directory and writes to /dev/full.
        fd = os.open(ROOT, os.O_RDONLY)
        try:
            result = subprocess.run([EXE], stdin=fd, capture_output=True, timeout=5)
            self.assertEqual(result.returncode, 1)
        finally:
            os.close(fd)
        with open("/dev/full", "wb") as full:
            result = subprocess.run([EXE], input=b"hello", stdout=full, timeout=5)
            self.assertEqual(result.returncode, 1)

    def test_header_cells_and_backpressure(self):
        data = b"\x07" * 512 + b"\x1b[1;31;48;2;1;2;3mHi\x1b[6n\x1b]7501;state=blocked\x07"
        header, cells = decode(run(data, "--dump", 2, 1), 2, 1)
        self.assertEqual(header, (1, 0, 1, 1, 0, 2, 6))
        self.assertEqual(cells, [(c, 1, 0x01010203, 1) for c in "Hi"])

    def test_status_and_reset(self):
        for state, expected in enumerate(["idle", "working", "blocked", "done", "error", "clear"]):
            data = b"\x1b]7501;state=" + expected.encode() + b"\x1b\\"
            header, _ = decode(run(data, "--dump", 2, 1), 2, 1)
            self.assertEqual(header[5], state % 5)
        data = b"\x1b]7501;?\x07\x1b]7501;state=error\x07\x1bc"
        header, _ = decode(run(data, "--dump", 2, 1), 2, 1)
        self.assertEqual(header[5], 0)
        self.assertGreater(header[6], 0)

    def test_osc7501_terminal_fixtures(self):
        path = Path(os.environ.get("RATTY_OSC_FIXTURES", ROOT.parent / "osc7501/tests/fixtures/parse.json"))
        states = ["idle", "working", "blocked", "done", "error"]
        count = 0
        for case in json.loads(path.read_text())["cases"]:
            if case.get("direction") == "reply":
                continue
            count += 1
            expect = case["expect"]
            for initial in ("working", "error"):
                data = ("\x1b]7501;state=" + initial + "\x07\x1b]7501;" + case["body"] + "\x1b\\").encode()
                header, cells = decode(run(data, "--dump", 2, 1, 7), 2, 1)
                state = "idle" if "clear" in expect else expect.get("report", {}).get("state", initial)
                self.assertEqual(header[5], states.index(state), case["name"])
                self.assertEqual(header[6] > 0, "feature" in expect, case["name"])
                self.assertEqual([c[0] for c in cells], [" ", " "], case["name"])
        self.assertEqual(count, 139)

    def test_deterministic_streams(self):
        rng = random.Random(7501)
        atoms = [b"\x1b[6n", b"\x1b[1;2H", b"\x1b[31m", b"\x1b]0;hi\x1b\\",
                 b"\x1b]7501;state=done\x07", b"\x1b[?25l", b"\r\n", b"\x1b[2J",
                 "👩‍💻é".encode(), b"\x1b7", b"\x1b8", b"\x1bc"]
        for cols, rows in [(1, 1), (2, 3), (9, 4), (80, 5)]:
            data = b"".join(rng.choice(atoms + [rng.randbytes(9)]) for _ in range(1000))
            full = run(data, "--dump", cols, rows, 65536, 4)
            header, _ = decode(full, cols, rows)
            self.assertLessEqual(header[4], 4)
            for chunk in (1, 2, 7, 16, 127):
                self.assertEqual(run(data, "--dump", cols, rows, chunk, 4), full)


if __name__ == "__main__":
    unittest.main()
