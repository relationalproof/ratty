"""Independent CPU paint policy for pixels and geometry supplied by libghostty-vt."""
from struct import pack, unpack_from

ALL = (-2147483648, 2147483647)


def render(probe, width, height, layers=ALL, *, incremental=False):
    command = b"J" if incremental else b"R"
    raw = probe(command + pack("<HHii", width, height, *layers), host_input=True)[2]
    if len(raw) != 16 + width * height * 4:
        raise ValueError("Invalid raster response")
    return (*unpack_from("<QII", raw), raw[16:])


def composite(images, geometry, layers=ALL):
    """Project each source rectangle onto its destination with rational alpha."""
    cols, rows, cw, ch = geometry
    width, height = cols * cw, rows * ch
    canvas = bytearray(width * height * 4)
    draws = [(p, image) for image in images if image for p in image[3]
             if p[4] and layers[0] <= p[1] <= layers[1]]
    for placement, (stride, _, pixels, _) in sorted(draws, key=lambda item: item[0][1]):
        _, _, _, _, _, x, y, w, h, sx, sy, sw, sh, ox, oy = placement
        if not sw or not sh:
            continue
        left, top = x * cw + ox, y * ch + oy
        for dy in range(max(0, top), min(height, top + h)):
            src_row = sy + (dy - top) * sh // h
            for dx in range(max(0, left), min(width, left + w)):
                src_col = sx + (dx - left) * sw // w
                i = (src_row * stride + src_col) * 4
                j = (dy * width + dx) * 4
                alpha = pixels[i+3]
                if alpha == 0:
                    continue
                if alpha == 255 or canvas[j+3] == 0:
                    canvas[j:j+4] = pixels[i:i+4]
                    continue
                front = alpha * 255
                back = canvas[j+3] * (255 - alpha)
                for k in range(3):
                    canvas[j+k] = int((front * pixels[i+k] + back * canvas[j+k]) / (front + back) + 0.5)
                canvas[j+3] = round((front + back) / 255)
    return bytes(canvas)


def equal_pixels(expected, actual, width, context):
    if actual == expected:
        return
    if len(actual) != len(expected):
        raise AssertionError((context, len(expected), len(actual)))
    first = next(i for i, pair in enumerate(zip(expected, actual)) if pair[0] != pair[1]) // 4
    y, x = divmod(first, width)
    rgba = slice(first * 4, first * 4 + 4)
    raise AssertionError(f"{context} pixel ({x},{y}) expected {expected[rgba].hex()}, got {actual[rgba].hex()}")
