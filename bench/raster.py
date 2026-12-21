"""Shared CPU renderer for the offscreen latency probe."""
from functools import lru_cache

import cairo
import gi

gi.require_version("Pango", "1.0")
gi.require_version("PangoCairo", "1.0")
from gi.repository import Pango, PangoCairo

from probes import COLS, ROWS

W, H = 10, 21
FONT = "monospace"
BASE = (0x12171F, 0xCF5353, 0x65C285, 0xE6BC6B, 0x608AD6, 0xBC81DF, 0x62C9CD, 0xD3D9E1,
        0x657886, 0xFF7979, 0x8CE4AE, 0xFFDF93, 0x95B6FF, 0xD8A3FF, 0x8AE7EC, 0xFFFFFF)


@lru_cache(maxsize=512)
def rgb(code, default):
    if code == 256:
        code = default
    if code < 16:
        code = BASE[code]
    elif code < 232:
        ramp = (0, 95, 135, 175, 215, 255)
        return tuple(ramp[(code - 16) // k % 6] / 255 for k in (36, 6, 1))
    elif code < 256:
        return ((8 + (code - 232) * 10) / 255,) * 3
    return tuple(((code >> k) & 255) / 255 for k in (16, 8, 0))


class Canvas:
    """Repaint changed rows, including the previous and current cursor rows."""

    def __init__(self):
        self.surface = cairo.ImageSurface(cairo.FORMAT_RGB24, COLS * W, ROWS * H)
        self.ctx = cairo.Context(self.surface)
        self.previous = [None] * ROWS
        self.layout = lru_cache(maxsize=512)(self._layout)

    def _layout(self, text, bold, italic):
        layout = PangoCairo.create_layout(self.ctx)
        font = Pango.FontDescription.from_string(FONT)
        font.set_absolute_size(15 * Pango.SCALE)
        if bold:
            font.set_weight(Pango.Weight.BOLD)
        if italic:
            font.set_style(Pango.Style.ITALIC)
        layout.set_font_description(font)
        layout.set_text(text, -1)
        return layout

    def paint(self, state):
        ctx = self.ctx
        cx, cy, visible = state["cursor"]
        for row in range(ROWS):
            y = row * H
            cells = state["cells"][row * COLS:(row + 1) * COLS]
            cursor = cx if visible and row == cy else None
            if self.previous[row] == (cells, cursor):
                continue
            self.previous[row] = cells, cursor
            ctx.set_source_rgb(*rgb(0, 0))
            ctx.rectangle(0, y, COLS * W, H)
            ctx.fill()
            for col, (text, width, fg, bg, ul, flags, underline) in enumerate(cells):
                if width == 2 or (not text and bg == 256 and not flags):
                    continue
                x, span = col * W, W * (2 if width == 1 else 1)
                ink, paper = rgb(fg, 7), rgb(bg, 0)
                if flags & 32:
                    ink, paper = paper, ink
                ctx.save()
                ctx.rectangle(x, y, span, H)
                ctx.clip()
                ctx.set_source_rgb(*paper)
                ctx.paint()
                if text and not flags & 64:
                    ctx.set_source_rgba(*ink, 0.6 if flags & 2 else 1)
                    ctx.move_to(x, y + 1)
                    PangoCairo.show_layout(ctx, self.layout(text, flags & 1, flags & 4))
                    if flags & 128:
                        ctx.rectangle(x, y + H // 2, span, 1)
                        ctx.fill()
                    if underline:
                        ctx.set_source_rgb(*(ink if ul == 256 else rgb(ul, 7)))
                        ctx.rectangle(x, y + H - 3, span, 1)
                        ctx.fill()
                ctx.restore()
            if cursor is not None:
                ctx.set_source_rgb(*rgb(15, 15))
                ctx.rectangle(cx * W, y, 2, H)
                ctx.fill()
        self.surface.flush()
