"""Run one Unix PTY in a GTK 4 window. All terminal state lives in Ratty."""
import errno
import fcntl
import os
import pty
import signal
import struct
import sys
import termios
import time

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Gdk", "4.0")
gi.require_version("GdkPixbuf", "2.0")
gi.require_version("PangoCairo", "1.0")
from gi.repository import Gdk, GdkPixbuf, Gio, GLib, Gtk, Pango, PangoCairo

from ratty import Terminal, pty_replies

CW, CH = 10, 20
KEYS = dict(BackSpace=53, Return=58, space=63, Tab=64, ISO_Left_Tab=64, Delete=68,
            End=69, Home=71, Insert=72, Page_Down=73, Page_Up=74, Down=75, Left=76,
            Right=77, Up=78, KP_Enter=97, Escape=120)
KEYS.update({f"F{i}": 120 + i for i in range(1, 26)})
KEYS.update({chr(97 + i): 20 + i for i in range(26)})
KEYS.update({str(i): 6 + i for i in range(10)})
PALETTE = [int(x, 16) for x in (
    "10161d f47676 91d78a e8c571 72afff ce96e2 63d9d0 d4dce4 "
    "728298 ff9191 abeda5 f9db8c 99c5ff e5b6ff 9ae8e2 f5f8fa").split()]
RAMP = [0, 95, 135, 175, 215, 255]
PALETTE.extend(r << 16 | g << 8 | b for r in RAMP for g in RAMP for b in RAMP)
PALETTE.extend(i * 0x010101 for i in range(8, 239, 10))


def color(ctx, value, default):
    rgb = PALETTE[default] if value == 256 else PALETTE[value] if value < 256 else value
    ctx.set_source_rgb(*(((rgb >> shift) & 255) / 255 for shift in (16, 8, 0)))


def mods(state):
    masks = Gdk.ModifierType
    return sum(bit for flag, bit in [(masks.SHIFT_MASK, 1), (masks.CONTROL_MASK, 2),
                                      (masks.ALT_MASK, 4), (masks.SUPER_MASK, 8)] if state & flag)


def encode_key(term, value, action, modifiers):
    base = Gdk.keyval_to_lower(value)
    code = KEYS.get(Gdk.keyval_name(base), 0)
    cp = Gdk.keyval_to_unicode(value)
    text = chr(cp) if cp >= 32 and cp != 127 else ""
    return term.key(code, action, modifiers, unshifted=Gdk.keyval_to_unicode(base), text=text)


def winsize(fd, cols, rows):
    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, cols * CW, rows * CH))


class Session:
    def __init__(self, master, cols, rows):
        self.master = master
        os.set_blocking(master, False)
        self.term = Terminal(cols, rows, 1500)
        self.term.image_limit(16 << 20)
        self.pending = bytearray()
        self.writer = None
        self.offset = 0
        self.selection = None
        self.dragging = False
        self.down = set()
        self.button = 0
        self.cache = {}
        self.tick = time.monotonic()
        self.term.resize(cols, rows, CW, CH)

    def send(self, data):
        if data and self.master >= 0:
            self.pending.extend(data)
            if self.writer is None:
                self.writer = GLib.io_add_watch(self.master, GLib.PRIORITY_DEFAULT, GLib.IO_OUT,
                                                self.flush)

    def flush(self, *_):
        try:
            n = os.write(self.master, self.pending)
            del self.pending[:n]
        except BlockingIOError:
            return True
        except OSError as exc:
            if exc.errno != errno.EIO:
                raise
            self.pending.clear()
        if self.pending:
            return True
        self.writer = None
        return False

    def drain(self):
        for reply in pty_replies(self.term.events()):
            self.send(reply)

    def feed(self, data):
        while data:
            data = data[self.term.feed(data):]
            self.drain()
        self.cache.clear()
        self.selection = None

    def resize(self, cols, rows):
        state = self.term.state()
        if (cols, rows) != (state.cols, state.rows):
            self.term.resize(cols, rows, CW, CH)
            winsize(self.master, cols, rows)
            self.drain()
            self.cache.clear()
            self.selection = None
            self.offset = 0

    def close(self):
        if self.writer is not None:
            GLib.source_remove(self.writer)
            self.writer = None
        if self.master >= 0:
            os.close(self.master)
            self.master = -1
            self.term.close()

    def row(self, y, cols):
        if y not in self.cache:
            self.cache[y] = [self.term.cell(x, y) for x in range(cols)]
        return self.cache[y]

    def selected_text(self):
        if not self.selection:
            return ""
        start, end = sorted(self.selection)
        cols = self.term.state().cols
        result = []
        for y in range(start[0], end[0] + 1):
            cells = self.row(y, cols)
            a = start[1] if y == start[0] else 0
            b = end[1] + 1 if y == end[0] else cols
            result.append("".join(c.text for c in cells[a:b]).rstrip())
            if y != end[0] and not cells[0].wrapped:
                result.append("\n")
        return "".join(result)

    def draw(self, _, ctx, width, height):
        s = self.term.state()
        self.offset = min(self.offset, s.history)
        color(ctx, 256, 0)
        ctx.paint()
        if s.placements and not self.offset:
            w, h = s.cols * CW, s.rows * CH
            rgba = self.term.paint(w, h)
            pixbuf = GdkPixbuf.Pixbuf.new_from_bytes(GLib.Bytes.new(rgba), GdkPixbuf.Colorspace.RGB,
                                                     True, 8, w, h, w * 4)
            Gdk.cairo_set_source_pixbuf(ctx, pixbuf, 0, 0)
            ctx.paint()
        layout = PangoCairo.create_layout(ctx)
        fonts = [Pango.FontDescription("Monospace " + style + " 12")
                 for style in ("", "Bold", "Italic", "Bold Italic")]
        bounds = sorted(self.selection) if self.selection else None
        for row in range(s.rows):
            y, top = row - self.offset, row * CH
            for x, cell in enumerate(self.row(y, s.cols)):
                if cell.kind == 3:
                    continue
                left, size = x * CW, CW * (2 if cell.kind == 2 else 1)
                fg, bg = cell.fg, cell.bg
                if cell.flags & 32:
                    fg, bg = (0 if bg == 256 else bg), (7 if fg == 256 else fg)
                if bounds and bounds[0] <= (y, x) <= bounds[1]:
                    bg, fg = 4, 0
                if bg != 256:
                    color(ctx, bg, 0)
                    ctx.rectangle(left, top, size, CH)
                    ctx.fill()
                if cell.flags & 64:
                    continue
                color(ctx, fg, 7)
                if cell.text.strip():
                    layout.set_font_description(fonts[(cell.flags & 1) | ((cell.flags & 4) >> 1)])
                    layout.set_text(cell.text, -1)
                    ctx.move_to(left, top)
                    PangoCairo.show_layout(ctx, layout)
                for bit, dy in ((8, CH - 2), (128, CH // 2), (256, 1)):
                    if cell.flags & bit:
                        ctx.rectangle(left, top + dy, size, 1)
                        ctx.fill()
        if s.visible and not self.offset:
            color(ctx, 6, 6)
            ctx.rectangle(s.x * CW, (s.y + 1) * CH - 3, CW, 3)
            ctx.fill()

    def attach(self, app):
        win = Gtk.ApplicationWindow(application=app, title="Ratty")
        s = self.term.state()
        win.set_default_size(s.cols * CW, s.rows * CH)
        area = Gtk.DrawingArea(focusable=True)
        win.set_child(area)
        area.set_draw_func(self.draw)
        area.connect("resize", lambda _, w, h: self.resize(max(1, min(400, w // CW)),
                                                          max(1, min(200, h // CH))))

        def receive(*_):
            try:
                data = os.read(self.master, 65536)
            except BlockingIOError:
                return True
            except OSError as exc:
                if exc.errno != errno.EIO:
                    raise
                data = b""
            if not data:
                self.reader = None
                win.close()
                return False
            self.feed(data)
            area.queue_draw()
            return True

        def refresh():
            now = time.monotonic()
            if self.term.tick(int((now - self.tick) * 1000)):
                area.queue_draw()
            self.tick = now
            return True

        self.reader = GLib.io_add_watch(self.master, GLib.PRIORITY_DEFAULT,
                                        GLib.IO_IN | GLib.IO_HUP | GLib.IO_ERR, receive)
        timer = GLib.timeout_add(32, refresh)

        def close(*_):
            if self.reader is not None:
                GLib.source_remove(self.reader)
            GLib.source_remove(timer)
            self.close()
            return False

        win.connect("close-request", close)

        def clipboard_ready(clipboard, result):
            if self.master < 0:
                return
            text = clipboard.read_text_finish(result)
            if not text:
                return
            data = text.encode()
            if not self.term.paste_check(data):
                self.send(self.term.paste(data))
                return
            dialog = Gtk.MessageDialog(transient_for=win, modal=True, buttons=Gtk.ButtonsType.OK_CANCEL,
                                       text="Paste text containing terminal controls or line breaks?")

            def confirm(box, response):
                if response == Gtk.ResponseType.OK and self.master >= 0:
                    self.send(self.term.paste(data))
                box.destroy()

            dialog.connect("response", confirm)
            dialog.present()

        def press(_, value, physical, state):
            modifiers = mods(state)
            base = Gdk.keyval_to_lower(value)
            if modifiers == 3 and base in (Gdk.KEY_c, Gdk.KEY_v):
                if base == Gdk.KEY_v:
                    area.get_clipboard().read_text_async(None, clipboard_ready)
                elif self.selection:
                    area.get_clipboard().set(self.selected_text())
                return True
            self.offset = 0
            self.selection = None
            self.send(encode_key(self.term, value, 2 if physical in self.down else 1, modifiers))
            self.down.add(physical)
            area.queue_draw()
            return True

        def release(_, value, physical, state):
            if physical in self.down:
                self.down.remove(physical)
                self.send(encode_key(self.term, value, 0, mods(state)))

        keys = Gtk.EventControllerKey()
        keys.set_propagation_phase(Gtk.PropagationPhase.CAPTURE)
        keys.connect("key-pressed", press)
        keys.connect("key-released", release)
        area.add_controller(keys)

        def focus(_, active):
            if self.master >= 0:
                self.send(self.term.focus(active))
            if not active:
                self.down.clear()
                self.button = 0

        listener = Gtk.EventControllerFocus()
        listener.connect("enter", focus, True)
        listener.connect("leave", focus, False)
        area.add_controller(listener)

        def point(x, y):
            s = self.term.state()
            return (min(s.rows - 1, max(0, int(y // CH))) - self.offset,
                    min(s.cols - 1, max(0, int(x // CW))))

        def click(gesture, _, x, y, action):
            modifiers = mods(gesture.get_current_event_state())
            button = {1: 1, 2: 3, 3: 2}.get(gesture.get_current_button(), 0)
            self.button = button if action == 0 else 0
            data = b""
            if not self.offset and not modifiers & 1 and not self.dragging:
                data = self.term.mouse(action, button, modifiers, action == 0, int(x), int(y))
                self.send(data)
            if button == 1 and not data and action == 0:
                self.dragging = True
                self.selection = (point(x, y), point(x, y))
            if action == 1:
                self.dragging = False
            area.queue_draw()

        def move(controller, x, y):
            self.pointer = (int(x), int(y))
            if self.dragging and self.selection:
                self.selection = (self.selection[0], point(x, y))
                area.queue_draw()
            elif not self.offset:
                self.send(self.term.mouse(2, self.button, mods(controller.get_current_event_state()),
                                          bool(self.button), int(x), int(y)))

        def wheel(controller, _, dy):
            modifiers = mods(controller.get_current_event_state())
            data = b""
            if not self.offset and not modifiers & 1:
                data = self.term.mouse(0, 4 if dy < 0 else 5, modifiers, False, *self.pointer)
            if data:
                self.send(data)
            else:
                self.offset = min(self.term.state().history, max(0, self.offset + (3 if dy < 0 else -3)))
                self.cache.clear()
                area.queue_draw()
            return True

        self.pointer = (0, 0)
        clicks = Gtk.GestureClick(button=0)
        clicks.connect("pressed", click, 0)
        clicks.connect("released", click, 1)
        area.add_controller(clicks)
        motion = Gtk.EventControllerMotion()
        motion.connect("motion", move)
        area.add_controller(motion)
        flags = Gtk.EventControllerScrollFlags
        scroll = Gtk.EventControllerScroll.new(flags.VERTICAL | flags.DISCRETE)
        scroll.connect("scroll", wheel)
        area.add_controller(scroll)
        win.present()
        area.grab_focus()


def main(command):
    if not Gdk.Display.get_default():
        raise SystemExit("A desktop display is required")
    cols, rows = 96, 30
    pid, master = pty.fork()
    if not pid:
        winsize(0, cols, rows)
        os.environ["TERM"] = "xterm-256color"
        command = command or [os.environ.get("SHELL", "/bin/sh")]
        os.execvp(command[0], command)
    session = Session(master, cols, rows)
    app = Gtk.Application(application_id="org.relationalproof.Ratty",
                          flags=Gio.ApplicationFlags.NON_UNIQUE)
    app.connect("activate", lambda app: session.attach(app))
    try:
        app.run([])
    finally:
        session.close()
        if os.waitpid(pid, os.WNOHANG)[0] == 0:
            try:
                os.kill(pid, signal.SIGHUP)
            except ProcessLookupError:
                pass
            os.waitpid(pid, 0)


if __name__ == "__main__":
    main(sys.argv[1:])
