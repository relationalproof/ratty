"""Drive the GTK host through a real PTY and the window's keyboard controller."""
import os
import pty
import select
import termios
import time
import tty
import unittest

import cairo

from desktop import CW, CH, Gdk, Gio, GLib, Gtk, Session, encode_key


def pump(condition, seconds=5):
    deadline = time.monotonic() + seconds
    context = GLib.MainContext.default()
    while not condition():
        if time.monotonic() > deadline:
            raise TimeoutError("The GTK event loop did not reach the expected state")
        context.iteration(False)
        time.sleep(0.001)


class Desktop(unittest.TestCase):
    def setUp(self):
        master, self.slave = pty.openpty()
        tty.setraw(self.slave)
        self.s = Session(master, 16, 4)
        self.addCleanup(os.close, self.slave)
        self.addCleanup(self.s.close)

    def receive(self, size):
        data = bytearray()
        while len(data) < size:
            pump(lambda: select.select([self.slave], [], [], 0)[0])
            data.extend(os.read(self.slave, size - len(data)))
        return bytes(data)

    def test_window(self):
        app = Gtk.Application(application_id="org.relationalproof.RattyTest",
                              flags=Gio.ApplicationFlags.NON_UNIQUE)
        self.assertTrue(app.register())
        self.s.attach(app)
        window = app.get_windows()[0]
        self.addCleanup(window.close)
        area = window.get_child()
        pump(lambda: area.get_width() > 0)
        os.write(self.slave, b"ab\x1b[6n\x1b[?1h")
        self.assertEqual(self.receive(6), b"\x1b[1;3R")
        controllers = area.observe_controllers()
        keys = next(x for x in controllers if isinstance(x, Gtk.EventControllerKey))
        keys.emit("key-pressed", Gdk.KEY_Up, 111, Gdk.ModifierType(0))
        keys.emit("key-released", Gdk.KEY_Up, 111, Gdk.ModifierType(0))
        self.assertEqual(self.receive(3), b"\x1bOA")
        self.assertEqual(encode_key(self.s.term, Gdk.KEY_c, 1, 2), b"\x03")
        self.assertEqual(encode_key(self.s.term, Gdk.KEY_A, 1, 1), b"A")
        self.s.selection = ((0, 0), (0, 1))
        shortcut = Gdk.ModifierType.SHIFT_MASK | Gdk.ModifierType.CONTROL_MASK
        keys.emit("key-pressed", Gdk.KEY_C, 54, shortcut)
        self.s.feed(b"\x1b[?2004h")
        keys.emit("key-pressed", Gdk.KEY_V, 55, shortcut)
        self.assertEqual(self.receive(14), b"\x1b[200~ab\x1b[201~")
        self.s.resize(40, 10)
        self.assertEqual(termios.tcgetwinsize(self.slave), (10, 40))
        self.assertEqual(self.s.term.state().cols, 40)

    def test_backpressure(self):
        data = bytes(range(256)) * 1024
        self.s.send(data)
        self.assertEqual(self.receive(len(data)), data)
        self.assertFalse(self.s.pending)
        self.s.feed(b"\x07" * 512 + b"\x1b[6n")
        self.assertEqual(self.receive(6), b"\x1b[1;1R")

    def test_pixels_and_selection(self):
        self.s.feed("\x1b[1;31;44mA界\x1b[m\r\nB".encode())
        self.s.selection = ((1, 0), (0, 0))
        self.assertEqual(self.s.selected_text(), "A界\nB")
        self.s.feed(b"\x1b[3;1H\x1b_Ga=T,i=7,f=24,s=1,v=1,c=1,r=1,C=1;/wAA\x1b\\")
        surface = cairo.ImageSurface(cairo.FORMAT_ARGB32, 16 * CW, 4 * CH)
        self.s.draw(None, cairo.Context(surface), 16 * CW, 4 * CH)
        pixel = (2 * CH + 2) * surface.get_stride() + 8
        self.assertEqual(bytes(surface.get_data()[pixel:pixel+4]), b"\x00\x00\xff\xff")


if __name__ == "__main__":
    unittest.main()
