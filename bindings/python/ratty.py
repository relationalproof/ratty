"""Owned Ratty sessions. Set RATTY_LIBRARY to the path of a trusted ABI 1 library."""
import ctypes as c
import os
import struct
from collections import namedtuple
import sys
from threading import Lock
from weakref import finalize


class _Bytes(c.Structure):
    _fields_ = [("data", c.c_void_p), ("length", c.c_size_t)]


class _State(c.Structure):
    _fields_ = ([(k, c.c_uint16) for k in ("cols", "rows", "x", "y", "snapshot_version")] +
                [(k, c.c_uint8) for k in ("visible", "pending_wrap", "alternate", "keyboard_flags")] +
                [("history", c.c_uint32)] +
                [(k, c.c_size_t) for k in ("images", "placements", "frames", "decoded_bytes", "pending_bytes")])


class _Cell(c.Structure):
    _fields_ = [("text", _Bytes), ("fg", c.c_uint32), ("bg", c.c_uint32),
                ("underline_color", c.c_uint32), ("flags", c.c_uint16), ("kind", c.c_uint8),
                ("underline", c.c_uint8), ("wrapped", c.c_uint8)]


class _Rect(c.Structure):
    _fields_ = [(k, c.c_uint32) for k in ("x", "y", "width", "height")]


class _Frame(c.Structure):
    _fields_ = [("pixels", _Bytes), ("damage", c.POINTER(_Rect)), ("count", c.c_size_t),
                ("stride", c.c_uint32)]


State = namedtuple("State", [k for k, _ in _State._fields_])
Cell = namedtuple("Cell", [k for k, _ in _Cell._fields_])
Rect = namedtuple("Rect", "x y width height")
Frame = namedtuple("Frame", "pixels damage stride")


_default = {"darwin": "libratty.1.dylib", "win32": "ratty.dll"}.get(sys.platform, "libratty.so.1")
_lib = c.CDLL(os.environ.get("RATTY_LIBRARY", _default))
if _lib.ratty_abi_version() != 1:
    raise ImportError("Expected Ratty ABI 1")

_ptr, _size, _u16, _u32 = c.c_void_p, c.c_size_t, c.c_uint16, c.c_uint32
_out = c.POINTER(_Bytes)
_lib.ratty_v1_new.argtypes = [_u16, _u16, _size, c.POINTER(_ptr)]
_lib.ratty_v1_restore.argtypes = [c.c_char_p, _size, c.POINTER(_ptr)]
_lib.ratty_v1_free.argtypes = [_ptr]
_lib.ratty_v1_free.restype = None
_lib.ratty_v1_feed.argtypes = [_ptr, c.c_char_p, _size, c.POINTER(_size)]
_lib.ratty_v1_resize.argtypes = [_ptr, _u16, _u16, _u32, _u32]
_lib.ratty_v1_text.argtypes = [_ptr, _out]
_lib.ratty_v1_events.argtypes = [_ptr, _out]
_lib.ratty_v1_snapshot.argtypes = [_ptr, _u16, _size, _out]
_lib.ratty_v1_reader_version.restype = _u16
_byte, _i32 = c.c_uint8, c.c_int32
_lib.ratty_v1_state.argtypes = [_ptr, c.POINTER(_State)]
_lib.ratty_v1_cell.argtypes = [_ptr, _u16, _i32, c.POINTER(_Cell)]
_lib.ratty_v1_dirty_rows.argtypes = [_ptr, _out]
_lib.ratty_v1_focus.argtypes = [_ptr, _byte, _out]
_lib.ratty_v1_paste_check.argtypes = [_ptr, c.c_char_p, _size, c.POINTER(_byte)]
_lib.ratty_v1_paste.argtypes = [_ptr, c.c_char_p, _size, _out]
_lib.ratty_v1_key.argtypes = [_ptr, _byte, _byte, _byte, _byte, _byte, _u32, c.c_char_p, _size, _out]
_lib.ratty_v1_mouse.argtypes = [_ptr, _byte, _byte, _byte, _byte, _i32, _i32, _out]
_lib.ratty_v1_image_limit.argtypes = [_ptr, _size]
_lib.ratty_v1_tick.argtypes = [_ptr, _u32, c.POINTER(_byte)]
_lib.ratty_v1_paint.argtypes = [_ptr, _u32, _u32, _out]
_lib.ratty_v1_repaint.argtypes = [_ptr, _u32, _u32, _i32, _i32, c.POINTER(_Frame)]
_lib.ratty_v1_drop_surface.argtypes = [_ptr]
ABI_VERSION = _lib.ratty_abi_version()
READER_VERSION = _lib.ratty_v1_reader_version()


def _check(status):
    if status:
        raise ValueError(f"Ratty status {status}")


def _number(n, kind):
    if not isinstance(n, int) or kind(n).value != n:
        raise ValueError("Integer out of range")
    return n


class Terminal:
    def __init__(self, cols, rows, history=0):
        self._open(_lib.ratty_v1_new, _number(cols, _u16), _number(rows, _u16), _number(history, _size))

    def _open(self, constructor, *args):
        self._lock = Lock()
        self._handle = _ptr()
        _check(constructor(*args, c.byref(self._handle)))
        self._release = finalize(self, _lib.ratty_v1_free, self._handle)

    @classmethod
    def restore(cls, data):
        obj = cls.__new__(cls)
        data = bytes(data)
        obj._open(_lib.ratty_v1_restore, data, len(data))
        return obj

    def __copy__(self):
        raise TypeError("Use snapshot and restore to clone a session")

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()

    def close(self):
        with self._lock:
            self._release()
            self._handle = _ptr()

    def feed(self, data):
        data = bytes(data)
        consumed = _size()
        with self._lock:
            _check(_lib.ratty_v1_feed(self._handle, data, len(data), c.byref(consumed)))
        return consumed.value

    def resize(self, cols, rows, width=8, height=16):
        with self._lock:
            _check(_lib.ratty_v1_resize(self._handle, _number(cols, _u16), _number(rows, _u16),
                                        _number(width, _u32), _number(height, _u32)))

    def _read(self, function, *args):
        out = _Bytes()
        with self._lock:
            _check(function(self._handle, *args, c.byref(out)))
            return c.string_at(out.data, out.length)

    def text(self):
        return self._read(_lib.ratty_v1_text).decode()

    def events(self):
        return self._read(_lib.ratty_v1_events)

    def snapshot(self, limit, reader=READER_VERSION):
        return self._read(_lib.ratty_v1_snapshot, _number(reader, _u16), _number(limit, _size))

    def state(self):
        out = _State()
        with self._lock:
            _check(_lib.ratty_v1_state(self._handle, c.byref(out)))
        return State(*(getattr(out, k) for k in State._fields))

    def cell(self, x, y):
        out = _Cell()
        with self._lock:
            _check(_lib.ratty_v1_cell(self._handle, _number(x, _u16), _number(y, _i32), c.byref(out)))
            text = c.string_at(out.text.data, out.text.length).decode()
        return Cell(text, *(getattr(out, k) for k in Cell._fields[1:]))

    def dirty_rows(self):
        return [row for row, in struct.iter_unpack("<H", self._read(_lib.ratty_v1_dirty_rows))]

    def focus(self, focused):
        return self._read(_lib.ratty_v1_focus, _number(focused, _byte))

    def _flag(self, fn, *args):
        out = _byte()
        with self._lock:
            _check(fn(self._handle, *args, c.byref(out)))
        return bool(out.value)

    def paste_check(self, data):
        data = bytes(data)
        return self._flag(_lib.ratty_v1_paste_check, data, len(data))

    def paste(self, data):
        data = bytes(data)
        return self._read(_lib.ratty_v1_paste, data, len(data))

    def key(self, key, action=1, mods=0, consumed=0, composing=False, unshifted=0, text=""):
        data = text.encode()
        return self._read(_lib.ratty_v1_key, _number(key, _byte), _number(action, _byte),
                          _number(mods, _byte), _number(consumed, _byte), _number(composing, _byte),
                          _number(unshifted, _u32), data, len(data))

    def mouse(self, action, button, mods, held, x, y):
        return self._read(_lib.ratty_v1_mouse, _number(action, _byte), _number(button, _byte),
                          _number(mods, _byte), _number(held, _byte), _number(x, _i32), _number(y, _i32))

    def image_limit(self, limit):
        with self._lock:
            _check(_lib.ratty_v1_image_limit(self._handle, _number(limit, _size)))

    def tick(self, elapsed_ms):
        return self._flag(_lib.ratty_v1_tick, _number(elapsed_ms, _u32))

    def paint(self, width, height):
        return self._read(_lib.ratty_v1_paint, _number(width, _u32), _number(height, _u32))

    def repaint(self, width, height, min_z=-2147483648, max_z=2147483647):
        out = _Frame()
        with self._lock:
            _check(_lib.ratty_v1_repaint(self._handle, _number(width, _u32), _number(height, _u32),
                                          _number(min_z, _i32), _number(max_z, _i32), c.byref(out)))
            damage = tuple(Rect(r.x, r.y, r.width, r.height) for r in out.damage[:out.count])
            return Frame(c.string_at(out.pixels.data, out.pixels.length), damage, out.stride)

    def drop_surface(self):
        with self._lock:
            _check(_lib.ratty_v1_drop_surface(self._handle))


def pty_replies(records):
    """Yield only PTY writes from an ABI 1 event batch, skipping host requests."""
    pos = 0

    def take(length):
        nonlocal pos
        pos += length
        if pos > len(records):
            raise ValueError("Truncated Ratty record")
        return records[pos - length:pos]

    def blob():
        return take(int.from_bytes(take(4), "little"))

    while pos < len(records):
        tag = take(1)[0]
        if tag == 6:
            yield blob()
        elif tag in (2, 3, 4, 5, 8, 12, 13):
            blob()
        elif tag == 7:
            take(1)
        elif tag in (9, 11):
            blob()
            take(1)
        elif tag == 10:
            blob()
            blob()
        elif tag not in (0, 1, 14):
            raise ValueError("Unknown Ratty event")
