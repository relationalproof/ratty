"""Compare complete Sixel RGBA output against libsixel on controlled fixtures."""
import ctypes as c
import json
from random import Random
from struct import unpack_from

from pixels import equal_pixels
from probes import ROOT, session

LIB = c.CDLL(str(ROOT / "build/public/sixel/libsixel.so"))
FREE = c.CDLL(None).free
FREE.argtypes = [c.c_void_p]
FREE.restype = None
LIB.sixel_decode_raw.argtypes = [
    c.c_char_p, c.c_int, c.POINTER(c.c_void_p), c.POINTER(c.c_int), c.POINTER(c.c_int),
    c.POINTER(c.c_void_p), c.POINTER(c.c_int), c.c_void_p,
]


def reference(body):
    data = b"\x1bP" + body + b"\x1b\\"
    pixels, palette = c.c_void_p(), c.c_void_p()
    w, h, count = c.c_int(), c.c_int(), c.c_int()
    status = LIB.sixel_decode_raw(data, len(data), c.byref(pixels), c.byref(w),
                                 c.byref(h), c.byref(palette), c.byref(count), None)
    try:
        if status or not (0 < w.value <= 256 and 0 < h.value <= 256 and 0 < count.value <= 256):
            raise ValueError(f"Invalid libsixel response for {body!r}")
        colors = c.string_at(palette, count.value * 3)
        table = [colors[i:i+3] + b"\xff" for i in range(0, len(colors), 3)]
        # All fixtures reserve index 255 for untouched pixels.
        blank = bytes(4) if body.startswith(b"0;1q") else table[0]
        rgba = b"".join(blank if i == 255 else table[i]
                        for i in c.string_at(pixels, w.value * h.value))
        return w.value, h.value, rgba
    finally:
        FREE(pixels)
        FREE(palette)


def cases():
    for index in [*range(16), 16, 17, 100, 220, 231, 232, 254]:
        yield f"q#{index}!4~".encode()
    for hue in range(0, 360, 30):
        yield f'0;1q"1;1;6;8#4;1;{hue};50;100!6@-!3B'.encode()
    for index in range(64):
        rng = Random(f"sixel-1-7501-{index}")
        w, bands = rng.randint(1, 48), rng.randint(1, 5)
        body = bytearray(f'0;{index%2}q"1;1;{w};{bands*6}'.encode())
        for k in range(1, 4):
            body.extend(f"#{k};2;{rng.randrange(101)};{rng.randrange(101)};{rng.randrange(101)}".encode())
        for band in range(bands):
            if band:
                body.extend(b"-")
            for k in range(1, 4):
                body.extend(f"$#{k}".encode())
                body.extend(rng.randrange(63, 127) for _ in range(w))
        yield bytes(body)


def main():
    sessions = pixels = 0
    with session("ratty") as probe:
        for index, body in enumerate(cases()):
            w, h, expected = reference(body)
            raw = probe(b"D" + body, host_input=True)[2]
            if len(raw) < 8 or unpack_from("<II", raw) != (w, h):
                raise AssertionError((index, body, w, h, raw[:8]))
            equal_pixels(expected, raw[8:], w, (index, body))
            sessions += 1
            pixels += w * h
    report = dict(reference="libsixel 1.10.5", generator="sixel-1", seed=7501,
                  sessions=sessions, pixels=pixels)
    (ROOT / "build/sixel.json").write_text(json.dumps(report, indent=2) + "\n")
    print(f"{sessions} Sixel images matched at {pixels} pixels")


if __name__ == "__main__":
    main()
