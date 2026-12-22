"""Compare Kitty replies, cells, stored pixels, and resolved placement rectangles."""
from base64 import b64encode
import json
import os
from pathlib import Path
from random import Random
from struct import pack, unpack_from
import unittest
import zlib

from probes import session
from pixels import composite, equal_pixels, render

SEED = int(os.environ.get("RATTY_GRAPHICS_SEED", "7501"))
CASES = int(os.environ.get("RATTY_GRAPHICS_CASES", "64"))
if CASES < 1:
    raise ValueError("Use a positive graphics session count")


def packet(command, data=None):
    body = b"" if data is None else b";" + b64encode(data)
    return b"\x1b_G" + command.encode() + body + b"\x1b\\"


def png(w, h, pixels):
    def chunk(tag, body):
        return pack(">I", len(body)) + tag + body + pack(">I", zlib.crc32(tag + body))

    scanlines = b"".join(b"\x00" + pixels[i:i+4*w] for i in range(0, len(pixels), 4*w))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0)) +
            chunk(b"IDAT", zlib.compress(scanlines)) + chunk(b"IEND", b""))


def image(probe, key):
    body = probe(b"G" + pack("<I", key), host_input=True)[2]
    if not body:
        return None
    w, h = unpack_from("<II", body)
    start = 8 + 4 * w * h
    if len(body) < start or (len(body) - start) % 60:
        raise ValueError("Invalid graphics frame")
    return w, h, body[8:start], sorted(unpack_from("<IiIIiiiIIIIIIII", body, i) for i in range(start, len(body), 60))


class Graphics(unittest.TestCase):
    groups = {}

    def compare(self, steps, key=7, chunk=1):
        keys = key if isinstance(key, tuple) else (key,)
        pixels = 0
        with (session("ratty", 1000, chunk=chunk) as a,
              session("ghostty", 1000, chunk=chunk) as b,
              session("ratty", 1000, chunk=chunk) as live):
            image(a, 0)
            image(live, 0)
            for i, data in enumerate([(10, 4, 8, 16), *steps]):
                if isinstance(data, tuple):
                    geometry = data
                    width, height = data[0] * data[2], data[1] * data[3]
                left, right = a(data)[2], b(data)[2]
                self.assertEqual(left, right, (i, data))
                self.assertEqual(live(data)[2], right, (i, data))
                a(b"V", host_input=True)
                references = [image(b, k) for k in keys]
                self.assertEqual([image(a, k) for k in keys], references, (i, data))
                expected = composite(references, geometry)
                actual = render(a, width, height)[3]
                equal_pixels(expected, actual, width, (i, data[:90]))
                _, count, area, cached = render(live, width, height, incremental=True)
                equal_pixels(expected, cached, width, ("incremental", i, data[:90]))
                self.assertLessEqual(area, width * height)
                self.assertLessEqual(count, 64)
                self.assertEqual(render(live, width, height, incremental=True)[1:], (0, 0, expected))
                pixels += width * height

        group = self.groups.setdefault(self._testMethodName.removeprefix("test_"),
                                       dict(sessions=0, checkpoints=0, pixels=0))
        group["pixels"] += pixels
        group["sessions"] += 1
        group["checkpoints"] += len(steps) + 1

    def test_seeded_sessions(self):
        seed, cases = SEED, CASES
        for index in range(cases):
            rng = Random(f"graphics-1-{seed}-{index}")
            w, h = rng.randint(2, 12), rng.randint(2, 20)
            channels = rng.choice([3, 4])
            raw = rng.randbytes(w * h * channels)
            cmd = f"a=t,i=7,s={w},v={h},f={channels * 8}"
            if channels == 4 and rng.getrandbits(1):
                cmd, raw = "a=t,i=7,f=100", png(w, h, raw)
            elif rng.getrandbits(1):
                cmd, raw = cmd + ",o=z", zlib.compress(raw)
            x, y = rng.randrange(w), rng.randrange(h)
            crop = f"x={x},y={y},w={rng.randint(1,w-x)},h={rng.randint(1,h-y)}"
            place = (f"a=p,i=7,p=3,C=1,z={rng.randint(-10,10)},q={rng.randrange(3)},"
                     f"c={rng.randint(1,5)},r={rng.randint(1,3)},{crop}")
            steps = [packet(cmd, raw), b"A" * rng.randint(1, 8), packet(place),
                     (rng.randint(10, 20), 5, 10, 20), b"\x1b[5;1H\n",
                     packet("a=d,d=i,i=7,p=3"), packet("a=d,d=I,i=7")]
            with self.subTest(seed=seed, index=index):
                self.compare(steps, chunk=rng.choice([1, 7, 64, 16384]))

    def test_transmissions(self):
        rng = Random(7501)
        for i in range(48):
            w, h = rng.randint(1, 12), rng.randint(1, 20)
            channels = (3, 4)[i % 2]
            raw = rng.randbytes(w * h * channels)
            cmd = f"a=t,i=7,s={w},v={h},f={channels * 8}"
            if i % 4 == 3:
                cmd, raw = "a=t,i=7,f=100", png(w, h, raw)
            elif i % 4 == 2:
                cmd, raw = cmd + ",o=z", zlib.compress(raw)
            with self.subTest(case=i):
                self.compare([packet(cmd, raw), packet("a=p,i=7,p=4,C=1"),
                              packet("a=d,d=i,i=7"), packet("a=d,d=I,i=7")],
                             chunk=(1, 7, 16384)[i % 3])

    def test_placements(self):
        for opts in ["C=1", "c=2,r=2", "r=1", "c=3", "U=1", "c=4,r=2,X=4,Y=5",
                     "c=3,X=1", "q=1", "q=2", "z=-3", "x=1,y=1,w=1,h=1", "c=1,r=3"]:
            with self.subTest(opts=opts):
                self.compare([b"\x1b[2;3H", packet("a=T,i=7,p=4,s=2,v=2,f=24," + opts, bytes(range(12)))])

    def test_alpha_and_clipping(self):
        rng = Random(274)
        for i in range(8):
            steps = [packet("a=T,i=7,p=1,z=-2,C=1,f=32,s=9,v=7,c=6,r=3", rng.randbytes(9*7*4)),
                     b"\x1b[2;4H", packet("a=T,i=8,p=2,z=1,C=1,s=7,v=5,c=8,r=4,X=2,Y=1",
                                        rng.randbytes(7*5*4)),
                     b"\x1b[4;1H\n", packet("a=d,d=Z,z=-2")]
            self.compare(steps, key=(7, 8))

    def test_parent_chains(self):
        parent = packet("a=T,i=7,p=1,C=1,s=1,v=1", b"ABC\xff")
        child = packet("a=T,i=8,p=2,P=7,Q=1,H=1,V=1,s=1,v=1", b"DEF\xff")
        unplaced = packet("a=t,i=9,s=1,v=1", b"XYZ\xff")
        for op in ["a=d,d=i,i=7", "a=d,d=I,i=7", "a=d,d=a", "a=d,d=A",
                   "a=p,i=7,p=1,P=8,Q=2", "a=p,i=7,p=1,P=7", "a=p,i=7,p=1,P=5",
                   "a=p,i=8,p=2,P=7,Q=5", "a=d,d=I,i=9,p=6", "a=p,i=7,p=1,C=1"]:
            self.compare([parent, child, unplaced, b"\x1b[2;4H", packet(op)], key=(7, 8, 9))
        self.compare([parent, child, packet("a=t,i=7,s=1,v=1", b"new\xff")], key=(7, 8))
        self.compare([parent, child, packet("a=p,i=8,p=3,P=8,Q=2,V=1"),
                      b"\x1b[4;1H\n", packet("a=d,d=I,i=7")], key=(7, 8))
        self.compare([packet("a=T,i=7,f=24,s=2,v=1,m=1", b"ABC"), packet("a=d,d=a"),
                      packet("a=T,i=7,f=24,s=1,v=1", b"DEF")])

    def test_geometry_limits(self):
        for opts in ["x=9,c=2,r=1", "x=9,c=2", "x=9,r=3", "x=9,y=9", "c=1", "r=1",
                     "c=4294967295,r=4294967295", "c=2,r=1,X=99,Y=99"]:
            self.compare([packet("a=T,i=7,p=1,C=1,f=24,s=7,v=2," + opts, bytes(range(42)))])

    def test_replacement(self):
        root = packet("a=T,i=7,p=1,s=1,v=1,C=1", b"abcd")
        for cmd in ["a=t,i=7,s=1,v=1", "a=t,i=7,s=1,v=2,m=1", "a=t,i=7,f=33",
                    "a=f,i=7,s=1,v=1", "a=f,i=7,s=2,v=1,r=6", "a=f,i=7,r=1,z=25"]:
            self.compare([root, packet(cmd, b"12345678"), packet("a=a,i=7,c=2")])
        self.compare([packet("a=t,I=7,s=1,v=1", b"abcd"), packet("a=d,d=I,i=1"),
                      packet("a=t,I=8,s=1,v=1", b"abcd")], key=1)
        self.compare([packet("a=T,s=1,v=1,C=1", b"abcd")], key=2147483647)

    def test_animation(self):
        self.compare([packet("a=t,i=7,s=1,v=1", b"abcd"), packet("a=f,i=7,s=1,v=1,z=10", b"xyz\xff"),
                      packet("a=a,i=7,c=2"), packet("a=c,i=7,r=2,c=1"), packet("a=a,i=7,c=1"),
                      packet("a=a,i=7,s=1"), packet("a=d,i=7,d=f,r=2")])
        for op in ["a=c,i=7,r=2,c=1", "a=a,i=7,c=2", "a=f,i=7,s=1,v=1"]:
            self.compare([packet(op, b"abcd")])

    def test_scroll_and_resize(self):
        self.compare([b"abc", packet("a=T,i=7,p=1,s=1,v=1,f=24,c=2,r=2,C=1", b"ABC"),
                      (12, 5, 10, 20), b"\x1b[5;1H\n", b"\n", b"\x1b[?47h", b"\x1b[?47l"])

    def test_lifetime(self):
        transmit = packet("a=T,i=7,p=1,s=1,v=1,f=24,C=1", b"ABC")
        for erase in [b"\x1b[2J", b"\x1b[2K", b"\x1b[4;1H\n\n\n\n\x1b[3J"]:
            self.compare([transmit, erase])
        for enter, leave in [(47, 47), (47, 1047), (1049, 1049)]:
            start = f"\x1b[?{enter}h".encode()
            self.compare([start, transmit, f"\x1b[?{leave}l".encode(), start])

    def test_multipart_and_error_replies(self):
        self.compare([packet("a=T,i=7,f=24,s=2,v=1,m=1", b"ABC"), packet("m=0", b"DEF")])
        for cmd in ["a=q,i=7", "a=p,i=7", "a=t,i=7,f=24,s=2,v=1", "a=q,i=7,t=f",
                    "a=t,i=7,f=33", "a=t,i=7,I=2", "a=t,i=7,f=24,s=1,v=1,o=z",
                    "a=q,i=7,s=1,v=1,f=24"]:
            with self.subTest(cmd=cmd):
                self.compare([packet(cmd, b"ABC")])
        self.compare([packet("a=t,I=7,s=1,v=1,f=24", b"ABC")], key=1)


if __name__ == "__main__":
    result = unittest.main(exit=False).result
    if not result.wasSuccessful() or not Graphics.groups:
        raise SystemExit(1)
    report = dict(reference="libghostty-vt 1.0.0", generator="graphics-1", seed=SEED,
                  sessions=sum(g["sessions"] for g in Graphics.groups.values()),
                  checkpoints=sum(g["checkpoints"] for g in Graphics.groups.values()),
                  renderers=["full", "incremental"],
                  pixels=sum(g["pixels"] for g in Graphics.groups.values()),
                  groups=Graphics.groups)
    print(f"{report['sessions']} graphics sessions matched at {report['checkpoints']} checkpoints (seed {SEED})")
    if path := os.environ.get("RATTY_GRAPHICS_REPORT"):
        Path(path).write_text(json.dumps(report, indent=2) + "\n")
