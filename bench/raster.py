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
    """Restore the old cursor cell and changed glyphs before painting the cursor."""

    def __init__(self):
        self.surface = cairo.ImageSurface(cairo.FORMAT_RGB24, COLS * W, ROWS * H)
        self.ctx = cairo.Context(self.surface)
        # An offscreen surface has no LCD subpixel order. Grayscale keeps
        # glyph coverage stable at the edge of a partially repainted span.
        options = cairo.FontOptions()
        options.set_antialias(cairo.ANTIALIAS_GRAY)
        self.ctx.set_font_options(options)
        self.previous = [None] * ROWS
        # All cells share the same Cairo transform and font options.
        self.context = PangoCairo.create_context(self.ctx)
        self.font = lru_cache(maxsize=4)(self._font)
        self.layout = lru_cache(maxsize=512)(self._layout)
        self.ascii_tiles = {}

    def _ascii_tile(self, text):
        # This cache has at most 95 entries. The cell background is opaque,
        # so the same pixels can replace a previous cursor or a styled cell.
        tile = self.ascii_tiles.get(text)
        if tile is None:
            tile = cairo.ImageSurface(cairo.FORMAT_RGB24, W, H)
            ctx = cairo.Context(tile)
            ctx.set_font_options(self.ctx.get_font_options())
            ctx.set_source_rgb(*rgb(0, 0))
            ctx.paint()
            ctx.set_source_rgb(*rgb(256, 7))
            ctx.move_to(0, 1)
            PangoCairo.show_layout(ctx, self.layout(text, 0, 0))
            self.ascii_tiles[text] = tile
        return tile

    def _font(self, bold, italic):
        font = Pango.FontDescription.from_string(FONT)
        font.set_absolute_size(15 * Pango.SCALE)
        if bold:
            font.set_weight(Pango.Weight.BOLD)
        if italic:
            font.set_style(Pango.Style.ITALIC)
        return font

    def _layout(self, text, bold, italic):
        layout = Pango.Layout.new(self.context)
        layout.set_font_description(self.font(bold, italic))
        layout.set_text(text, -1)
        return layout

    def paint(self, state):
        ctx = self.ctx
        cx, cy, visible = state["cursor"]
        grouped = state.get("cell_rows")
        for row in range(ROWS):
            cells = grouped[row] if grouped is not None else tuple(state["cells"][row * COLS:(row + 1) * COLS])
            cursor = cx if visible and row == cy else None
            previous = self.previous[row]
            if previous is not None and cells is previous[0] and cursor == previous[1]:
                continue
            left, right = 0, COLS
            if previous is not None:
                old, old_cursor = previous
                # Grouped frames reuse immutable row tuples. Check cursor
                # damage even when the decoder reused all the glyphs.
                if cells is old or cells == old:
                    if cursor == old_cursor:
                        continue
                    # The new cursor is an opaque overlay. A jump across a
                    # line only damages the glyph under the previous cursor.
                    if old_cursor is None:
                        right = 0
                    else:
                        left, right = old_cursor, old_cursor + 1
                elif (old_cursor is not None and cells[old_cursor] != old[old_cursor]
                      and cells[:old_cursor] == old[:old_cursor]
                      and cells[old_cursor+1:] == old[old_cursor+1:]):
                    # A single typed glyph often replaces the cursor cell.
                    # Validate both sides before skipping the boundary scans.
                    left, right = old_cursor, old_cursor + 1
                else:
                    while cells[left] == old[left]:
                        left += 1
                    # A short insert often leaves most of the row intact.
                    # Compare the common suffix in blocks before finding
                    # its exact boundary, including wide cell tails.
                    while right - left > 16 and cells[right-16:right] == old[right-16:right]:
                        right -= 16
                    while cells[right - 1] == old[right - 1]:
                        right -= 1
                    if old_cursor is not None:
                        left = min(left, old_cursor)
                        right = max(right, old_cursor + 1)
                # The cursor can cover just the tail. Clearing that area
                # requires redrawing the glyph from its leading cell.
                if left and cells[left][1] == 2:
                    left -= 1
                if 0 < right < COLS and cells[right - 1][1] == 1:
                    right += 1
            y = row * H
            self.previous[row] = cells, cursor
            ctx.set_source_rgb(*rgb(0, 0))
            ctx.rectangle(left * W, y, (right - left) * W, H)
            ctx.fill()
            for col in range(left, right):
                text, width, fg, bg, ul, flags, underline = cells[col]
                if width == 2 or (not text and bg == 256 and not flags):
                    continue
                x, span = col * W, W * (2 if width == 1 else 1)
                if (width == flags == underline == 0 and fg == bg == 256
                        and len(text) == 1 and " " <= text <= "~"):
                    ctx.set_source_surface(self._ascii_tile(text), x, y)
                    ctx.rectangle(x, y, W, H)
                    ctx.fill()
                    continue
                ink, paper = rgb(fg, 7), rgb(bg, 0)
                if flags & 32:
                    ink, paper = paper, ink
                ctx.save()
                ctx.rectangle(x, y, span, H)
                ctx.clip()
                # The entire damage span already has the default background.
                if bg != 256 or flags & 32:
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
