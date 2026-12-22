"""Drive the installed C ABI directly from the public input corpus."""
import ctypes as c
import json
import struct
from collections import Counter
from input_check import sessions
from probes import ROOT, session


class Bytes(c.Structure):
    _fields_ = [("data", c.c_void_p), ("length", c.c_size_t)]


lib = c.CDLL(str(ROOT / "build/abi/libratty.so.1"))
handle, byte, size, data = c.c_void_p, c.c_uint8, c.c_size_t, c.c_char_p
out = c.POINTER(Bytes)
u16, u32 = c.c_uint16, c.c_uint32


def bind(name, *args):
    f = getattr(lib, "ratty_v1_" + name)
    f.argtypes = args
    f.restype = c.c_int32
    return f


create = bind("new", u16, u16, size, c.POINTER(handle))
destroy = bind("free", handle)
destroy.restype = None
resize = bind("resize", handle, u16, u16, u32, u32)
feed = bind("feed", handle, data, size, c.POINTER(size))
key = bind("key", handle, byte, byte, byte, byte, byte, u32, data, size, out)
mouse = bind("mouse", handle, byte, byte, byte, byte, c.c_int32, c.c_int32, out)
paste = bind("paste", handle, data, size, out)
focus = bind("focus", handle, byte, out)


def check(code):
    if code:
        raise RuntimeError(f"C ABI returned {code}")


def encode(t, event):
    b = Bytes()
    if event[0] == ord("K"):
        check(key(t, *struct.unpack_from("<5BI", event, 1), event[10:], len(event) - 10, c.byref(b)))
    elif event[0] == ord("M"):
        check(mouse(t, *struct.unpack_from("<4Bii", event, 1), c.byref(b)))
    elif event[0] == ord("P"):
        check(paste(t, event[1:], len(event) - 1, c.byref(b)))
    elif event[0] == ord("F"):
        check(focus(t, event[1], c.byref(b)))
    else:
        raise ValueError(event)
    return c.string_at(b.data, b.length)


def main():
    counts = Counter()
    for group, mode, events in sessions():
        t = handle()
        check(create(96, 26, 0, c.byref(t)))
        try:
            with session("ghostty") as reference:
                if group == "mouse":
                    check(resize(t, 320, 26, 10, 21))
                    reference((320, 26))
                if mode:
                    n = size()
                    check(feed(t, mode, len(mode), c.byref(n)))
                    if n.value != len(mode):
                        raise RuntimeError("Incomplete setup")
                    reference(mode)
                for event in events:
                    actual = encode(t, event)
                    expected = reference(event, host_input=True)[2]
                    if actual != expected:
                        raise AssertionError((group, mode, event, actual, expected))
                    counts[group] += 1
        finally:
            destroy(t)
    if dict(counts) != json.loads((ROOT / "bench/input_counts.json").read_text()):
        raise AssertionError(counts)
    (ROOT / "build/abi-input.json").write_text(json.dumps(dict(counts), indent=2) + "\n")
    print(sum(counts.values()), "C ABI input events matched")


if __name__ == "__main__":
    main()
