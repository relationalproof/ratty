"""Compare terminal behavior with independent libghostty-vt helpers."""
from itertools import product
import json
import re
import struct
import sys
import unittest

from probes import ROOT, decode, session

sys.path.insert(0, str(ROOT / "tests"))
from placement_cases import placements


def event(tag, payload):
    return tag + struct.pack("<I", len(payload)) + payload


class Oracles(unittest.TestCase):
    def test_scrolling_above_fixed_footers(self):
        actions = (b"\n", b"\x1bD", b"\x1b[0S", b"\x1b[2S", b"\x1b[99S", b"\x1b[2M")
        checked = 0
        for history, chunk in product((0, 1, 2, 128), (1, 16384)):
            with session("ratty", history, chunk=chunk) as a, session("ghostty", history, chunk=chunk) as b:
                for top, bottom, action, style in product((1, 2), (3, 4, 5), actions, (b"", b"\x1b[44m")):
                    with self.subTest(history=history, chunk=chunk, margins=(top, bottom),
                                      action=action, style=style):
                        for engine in (a, b):
                            engine.restart(history, chunk)
                        region = f"\x1b[{top};{bottom}r\x1b[{bottom};1H".encode()
                        # Grow after resetting margins so retained rows can
                        # reappear above the cursor and the original footer.
                        for step in ((6, 5), b"A\r\nB\r\nC\r\nD\r\nE", region + style,
                                     action, b"\x1b[6n", b"\x1b[r", (6, 7)):
                            self.assertEqual(a(step)[2], b(step)[2], step)
                        checked += 1
        self.assertEqual(checked, 576)

    def test_clipped_active_and_saved_cursor_wrap(self):
        widths = (1, 2, 4, 8)
        with session("ratty", 128, chunk=1) as a, session("ghostty", 128, chunk=1) as b:
            for width, cols, rows, saved in product(widths, widths, (1, 2, 3), (False, True)):
                with self.subTest(width=width, cols=cols, rows=rows, saved=saved):
                    for engine in (a, b):
                        engine.restart(128, 1)
                    # Keep the last row occupied so the first row moves into history.
                    data = b"\x1b[4;1HX\x1b[1;1H" + b"Z" * width
                    if saved:
                        data += b"\x1b7\x1b[4;1H"
                    query = (b"\x1b8" if saved else b"") + b"\x1b[6n"
                    for step in ((width, 4), data, (cols, rows), query, b"Y"):
                        self.assertEqual(a(step)[2], b(step)[2], step)

    def test_kitty_metric_transitions(self):
        from test_graphics import image, packet

        axes = [(1, 3), (1, 2), ("", "c=2"), ("", "r=3"),
                ("", "X=2,Y=3", "X=12,Y=18"), ("", "C=1"), (False, True)]
        checked = 0
        with session("ratty") as a, session("ghostty") as b:
            for w, h, cols, rows, offset, move, known in product(*axes):
                command = ",".join(filter(bool, [f"a=T,i=7,t=d,s={w},v={h}", cols, rows, offset, move]))
                with self.subTest(command=command, known=known):
                    for engine in (a, b):
                        engine.restart(0, 1)
                        image(engine, 0)
                    if known:
                        self.assertEqual(a((96, 26, 2, 2))[2], b((96, 26, 2, 2))[2])
                    self.assertEqual(a(b"abc")[2], b(b"abc")[2])
                    upload = packet(command, b"RGBA" * (w * h))
                    for step in (upload, (96, 26, 8, 16), (96, 26, 1, 1), (96, 26, 20, 25)):
                        self.assertEqual(a(step)[2], b(step)[2], step)
                        a(b"V", host_input=True)
                        expected = image(b, 7)
                        self.assertIsNotNone(expected)
                        self.assertTrue(expected[3])
                        self.assertEqual(image(a, 7), expected, step)
                        checked += 1
        self.assertEqual(checked, 768)

    def test_kitty_split_terminators(self):
        from test_graphics import image, packet

        steps = [packet("a=T,i=7,t=d,C=1,s=1,v=1", b"RGBA"),
                 packet("a=p,i=7,p=3,C=1"), packet("a=d,d=i,i=7,p=3"),
                 packet("a=T,i=8,m=1,C=1,s=2,v=1", b"abc"),
                 packet("m=0", b"defgh"), packet("a=d,d=A")]
        with session("ratty", chunk=1) as a, session("ghostty", chunk=1) as b:
            for engine in (a, b):
                image(engine, 0)
                engine((8, 4, 8, 16))
            for command in steps:
                for data in (command[:-1], command[-1:]):
                    self.assertEqual(a(data)[2], b(data)[2], command)
                    a(b"V", host_input=True)
                    for ident in (7, 8):
                        self.assertEqual(image(a, ident), image(b, ident), (command, data, ident))

    def test_placement_migration(self):
        from test_graphics import image

        checked = 0
        for name, prefix, body, tail in placements():
            with session("ratty", chunk=1) as a, session("ghostty", chunk=1) as b:
                for engine in (a, b):
                    image(engine, 0)
                    engine((8, 3, 8, 16))
                for step in (prefix, (12, 4, 8, 16), body, tail):
                    self.assertEqual(a(step)[2], b(step)[2], (name, step))
                    a(b"V", host_input=True)
                    for ident in (7, 8, 9):
                        self.assertEqual(image(a, ident), image(b, ident), (name, step, ident))
                    checked += 1
        self.assertEqual(checked, 48)

    def test_image_layers(self):
        from test_graphics import image, packet

        with session("ratty", 1000) as a, session("ghostty", 1000) as b:
            image(a, 0)
            image(b, 0)
            expected = []
            for step in [(10, 4, 8, 16), packet("a=T,i=7,p=1,C=1,f=24,s=1,v=1,c=2,r=2,z=-1", b"abc"),
                         b"\x1b[2;4H", packet("a=T,i=8,p=2,C=1,f=24,s=1,v=1,c=3,r=1,z=1", b"def"),
                         b"\x1b[3;2H", packet("a=T,i=9,p=3,C=1,f=24,s=1,v=1,c=1,r=2,z=-1073741825", b"ghi")]:
                self.assertEqual(a(step)[2], b(step)[2])
            for layer, ident in enumerate([9, 7, 8]):
                stored = image(a, ident)
                self.assertEqual(stored, image(b, ident))
                (placement, z, cols, rows, visible, x, y, *_), = stored[3]
                self.assertTrue(visible)
                expected.append((ident, placement, z, cols, rows, x, y))
                rect = b(b"R" + bytes([layer]), host_input=True)[2]
                self.assertEqual(struct.unpack("<5I", rect), (ident, x, y, x + cols - 1, y + rows - 1))
            drawn = b(b"I", host_input=True)[2]
            self.assertEqual(sorted(struct.iter_unpack("<IIiIIii", drawn)), sorted(expected))

    def test_automatic_placement_ids(self):
        from test_graphics import image, packet

        def put(ident, extra=""):
            return packet(f"a=T,i={ident},C=1,s=1,v=1" + extra, b"abc\xff")

        def place(ident, extra=""):
            return packet(f"a=p,i={ident},C=1" + extra)

        # The two namespaces can expose the same numeric ID. Only the named
        # placement can be selected explicitly for a parent or deletion.
        changes = (packet("a=d,d=a"), packet("a=d,d=A"), b"\x1b[2J", b"\x1bc",
                   b"\x1b[?1049h", b"\x1b[?1049h\x1b[?1049l", packet("a=d,d=i,i=7"),
                   packet("a=d,d=I,i=7"), place(7, ",p=1"), place(7))
        cases = [[put(7), change, put(8), place(8)] for change in changes]
        cases.extend([
            [put(7), place(7), place(7, ",p=1"), packet("a=d,d=i,i=7,p=1"), place(7)],
            [put(7), b"\x1b[2;2H", put(8), b"\x1b[3;3H", place(8), put(9, ",P=8"),
             packet("a=d,d=p,x=2,y=2")],
            [put(7), put(8), put(9, ",P=8,Q=1"), place(8, ",p=1"), put(9, ",P=8,Q=1")],
            [put(7), b"\x1b[?1049h", put(8), b"\x1b[?1049l", b"\x1b[?1049h", put(9)],
            [put(7), put(8, ",p=1"), put(9, ",P=8"), place(7)],
            [put(7), put(8, ",U=1,c=1,r=1"), put(9)],
            [put(7), put(8), put(7), put(9)],
        ])
        checked = 0
        for chunk in (1, 7, 16384):
            for index, steps in enumerate(cases):
                with session("ratty", chunk=chunk) as a, session("ghostty", chunk=chunk) as b:
                    for engine in (a, b):
                        image(engine, 0)
                        engine((8, 4, 8, 16))
                    for step, data in enumerate(steps):
                        case = (chunk, index, step, data)
                        self.assertEqual(a(data)[2], b(data)[2], case)
                        a(b"V", host_input=True)
                        for ident in (7, 8, 9):
                            self.assertEqual(image(a, ident), image(b, ident), (case, ident))
                        checked += 1
        self.assertEqual(checked, 222)

    def test_cursor_override(self):
        from input_check import key

        with session("ratty") as a, session("ghostty") as b:
            for normal, application in [(b"h", b"l"), (b"l", b"h")]:
                a(b"\x1b[?1" + normal)
                b(b"\x1b[?1" + application)
                for code in range(75, 79):
                    request = key(code)
                    actual = a(request, host_input=True)[2]
                    self.assertEqual(actual, b(b"k" + request[1:], host_input=True)[2])
                    self.assertNotEqual(actual, b(request, host_input=True)[2])

    def test_output_and_adjustment(self):
        with session("ratty") as a, session("ghostty") as b:
            for step in [(16, 4), b"\x1b]133;A\x07$ \x1b]133;B\x07foo\r\n\x1b]133;C\x07one two\r\n"
                         b"\x1b]133;D\x07\x1b]133;A\x07$ "]:
                self.assertEqual(a(step)[2], b(step)[2])
            self.assertEqual(b(b"e\x02\x01", host_input=True)[2], a(b"A\x02\x01", host_input=True)[2])
            self.assertEqual(b(b"e\x00\x00", host_input=True)[2], b"")
            extended = a(bytes([97, 0, 1, 3, 1]), host_input=True)[2]
            self.assertEqual(b(b"j\x01\x01", host_input=True)[2], extended)

    def test_color_scheme(self):
        with session("ratty") as a, session("ghostty") as b:
            for op in [b"x", b"\x1b[?2031h", b"\x1b[?2031s\x1b[?2031l", b"\x1b[?2031r", b"\x1bc"]:
                self.assertEqual(a(op)[2], b(op)[2])
                for scheme in [0, 1]:
                    request = bytes([ord("f"), scheme])
                    self.assertEqual(a(request, host_input=True)[2], b(request, host_input=True)[2])

    def test_palette_metrics(self):
        def linear(c):
            value = c / 255
            return value / 12.92 if value <= 0.04045 else ((value + 0.055) / 1.055) ** 2.4

        with session("ratty") as a, session("ghostty") as b:
            palettes = []
            for variant in range(3):
                data = b(bytes([ord("p"), variant]), host_input=True)[2]
                palette = list(struct.iter_unpack("<3B3d", data))
                self.assertEqual(len(palette), 256)
                palettes.append(palette)
                for r, g, blue, luminance, perceived, contrast in palette:
                    expected = 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(blue)
                    self.assertAlmostEqual(luminance, expected)
                    self.assertAlmostEqual(perceived, (0.299*r + 0.587*g + 0.114*blue) / 255)
                    low, high = sorted((expected, palette[0][3]))
                    self.assertAlmostEqual(contrast, (high + 0.05) / (low + 0.05))
                self.compare_rgb(a, b, [entry[:3] for entry in palette])
            for generated in palettes[1:]:
                self.assertEqual(generated[:16], palettes[0][:16])
            self.assertEqual(palettes[1][232:], palettes[2][232:][::-1])

    def compare_rgb(self, a, b, colors):
        # Feed the reference RGB values as truecolor SGR in bounded rows.
        for start in range(0, len(colors), 80):
            group = colors[start:start + 80]
            text = b"\r" + b"".join(b"\x1b[38;2;%d;%d;%dmX" % rgb for rgb in group)
            frame = a(text)[2]
            self.assertEqual(frame, b(text)[2])
            cells = decode(frame)["cells"]
            self.assertEqual([cell[2] for cell in cells[:len(group)]],
                             [0x1000000 | (r << 16) | (g << 8) | blue for r, g, blue in group])

    def test_x11_catalog(self):
        with session("ratty") as a, session("ghostty") as b:
            data = b(b"x", host_input=True)[2]
            count, = struct.unpack_from("<I", data)
            self.assertGreater(count, 700)
            offset = 4
            colors = []
            for _ in range(count):
                length, = struct.unpack_from("<I", data, offset)
                offset += 4
                name = data[offset:offset + length]
                offset += length
                rgb = data[offset:offset + 3]
                offset += 3
                self.assertTrue(name)
                self.assertEqual(b(b"c0=" + name, host_input=True)[2], b"\0" + rgb, name)
                colors.append(tuple(rgb))
            self.assertEqual(offset, len(data))
            self.compare_rgb(a, b, colors)

    def test_write_boundaries(self):
        with session("ratty") as a, session("ghostty") as b:
            metadata = json.loads(b(b"i", host_input=True)[2])
            self.assertEqual(metadata["library_version"], "1.0.0")
            self.assertEqual(metadata["abi"]["endian"], "little")
            flags = metadata["types"]["GhosttyTerminalBoundary"]["values"]
            for kind, prefix, body in [("OSC", b"\x1b]", b"7400;hello"), ("APC", b"\x1b_", b"test"),
                                       ("DCS", b"\x1bP", b"xx")]:
                remaining = b"pre" + prefix + body + b"\x1b\\post"
                for boundary in ["START", "END"]:
                    mask = flags[kind + "_" + boundary]
                    response = b(bytes([ord("B"), mask]) + remaining, host_input=True)[2]
                    consumed, reached = struct.unpack("<II", response)
                    self.assertEqual(reached, mask)
                    self.assertTrue(0 < consumed < len(remaining))
                    a(remaining[:consumed])
                    remaining = remaining[consumed:]
                # A stop on ESC leaves the second ST byte for the next write.
                self.assertIn(remaining, (b"\\post", b"post"))
                self.assertEqual(a(remaining)[2], b(remaining)[2])

    def test_compressed_scrollback(self):
        with session("ratty", 1000) as a, session("ghostty", 1000) as b:
            def compress(mode):
                return struct.unpack("<QB", b(bytes([ord("C"), mode]), host_input=True)[2])

            token, _ = compress(0)
            text = b"".join(b"row %04d\r\n" % n for n in range(800))
            self.assertEqual(a(text)[2], b(text)[2])
            updated, state = compress(0)
            self.assertNotEqual(updated, token)
            self.assertIn(state, (1, 2))
            self.assertEqual(compress(1), (updated, 2))
            for offset in [0, 20, 254]:
                label = b(bytes([ord("b"), offset]), host_input=True)[2]
                self.assertEqual(struct.unpack("<3I", label), (801, offset, 26))
                visible = decode(b(b"\x1b[0m")[2])["cells"]
                self.assertEqual("".join(cell[0] for cell in visible[:8]), f"row {offset:04d}")
            bottom = b(b"b\xff", host_input=True)[2]
            self.assertEqual(struct.unpack("<3I", bottom), (801, 775, 26))
            self.assertEqual(a(b"\x1b[0m")[2], b(b"\x1b[0m")[2])

    def test_animation_clock(self):
        from test_graphics import image, packet

        for gap in [0, 40]:
            with session("ratty") as a, session("ghostty") as b:
                for engine in (a, b):
                    image(engine, 0)
                for step in [(96, 26, 10, 21), packet("a=t,i=7,s=1,v=1", b"abcd"),
                             packet("a=f,i=7,s=1,v=1,z=10", b"xyz\xff"),
                             packet(f"a=a,i=7,r=1,z={gap},s=3,v=1")]:
                    self.assertEqual(a(step)[2], b(step)[2])
                self.assertEqual(b(b"t" + struct.pack("<I", 900), host_input=True)[2], b"")
                self.assertEqual(a(b"t" + struct.pack("<I", 100), host_input=True)[2], b"\0")
                place = packet("a=p,i=7,C=1")
                self.assertEqual(a(place)[2], b(place)[2])
                previous = 1000
                for now in [1000, 1039, 1040, 1049, 1050, 1090, 2000, 2009, 2010]:
                    before = image(a, 7)
                    changed = a(b"t" + struct.pack("<I", now - previous), host_input=True)[2]
                    due, = struct.unpack("<Q", b(b"t" + struct.pack("<I", now), host_input=True)[2])
                    self.assertGreater(due, now)
                    current = image(a, 7)
                    self.assertEqual(current, image(b, 7), (gap, now))
                    self.assertEqual(changed, bytes([before != current]))
                    previous = now

    def test_animation_schedule(self):
        from itertools import product
        from test_graphics import image, packet

        controls = ("", "s=1", "c=2", "s=1,c=1", "r=2,z=-1", "s=2", "c=3", "v=2")
        # Apply commands both during the first loop and after finite
        # animations have exhausted their budget. Restore before each change.
        late = ("s=3", "s=2", "s=1,c=1", "v=1", "v=2", "v=4", "c=1", "s=3,v=2")
        changes = [(1015, cmd) for cmd in controls] + [(1075, cmd) for cmd in late]
        for case in product((2, 3), (1, 2, 3), (0, 10), changes):
            state, loops, gap, (at, control) = case
            with session("ratty") as a, session("ghostty") as b:
                for engine in (a, b):
                    image(engine, 0)
                for step in [(8, 4, 10, 21), packet("a=T,i=7,C=1,s=1,v=1", b"aaa\xff"),
                             packet("a=f,i=7,s=1,v=1,z=10", b"bbb\xff"),
                             packet("a=f,i=7,s=1,v=1,z=10", b"ccc\xff"),
                             packet(f"a=a,i=7,r=1,z={gap},s={state},v={loops}")]:
                    self.assertEqual(a(step)[2], b(step)[2], case)
                previous = 1000

                def check(now):
                    nonlocal previous
                    elapsed = now - previous
                    delay = a(b"y" + struct.pack("<I", elapsed), host_input=True)[2]
                    due = b(b"t" + struct.pack("<I", now), host_input=True)[2]
                    expected = struct.pack("<I", struct.unpack("<Q", due)[0] - now) if due else b""
                    self.assertEqual(delay, expected, (case, now, elapsed))
                    self.assertEqual(image(a, 7), image(b, 7), (case, now, elapsed))
                    previous = now

                for now in range(1000, 1140, 5):
                    check(now)
                    # Account for elapsed time before changing playback state.
                    change = control if now == at else ""
                    if now == at + 20 and "s=1" in control:
                        change = "s=3"
                    if change:
                        a(b"V", host_input=True)
                        data = packet("a=a,i=7," + change)
                        self.assertEqual(a(data)[2], b(data)[2], case)
                        check(now)

    def test_concurrent_animations(self):
        from itertools import product
        from test_graphics import image, packet

        edits = ("a=a,c=1", "a=a,c=2", "a=a,c=4", "a=a,s=1", "a=a,s=3", "a=a,r=2,z=-1",
                 "a=d,d=f,r=0", "a=d,d=f,r=1", "a=d,d=f,r=2", "a=d,d=f,r=3", "a=d,d=f,r=99",
                 "a=f,s=1,v=1,z=11")
        for case in product((2, 3), (1, 2, 3), (7, 13), edits):
            state, loops, gap, edit = case
            with session("ratty") as a, session("ghostty") as b:
                for engine in (a, b):
                    image(engine, 0)
                    engine((8, 4, 10, 21))
                for ident, ms, s, v in ((7, gap, state, loops), (8, 10, 3, 2)):
                    for op in (packet(f"a=T,i={ident},p={ident},C=1,s=1,v=1", b"aaa\xff"),
                               packet(f"a=f,i={ident},s=1,v=1,z={ms}", b"bbb\xff"),
                               packet(f"a=f,i={ident},s=1,v=1,z={ms}", b"ccc\xff"),
                               packet(f"a=a,i={ident},r=1,z={ms},s={s},v={v}")):
                        self.assertEqual(a(op)[2], b(op)[2], case)
                previous = 0
                # Sample immediately before and after the edit, then cross
                # both deadlines with irregular updates from the same host.
                for now in (0, 3, 10, 14, 17, 17, 20, 24, 30, 43, 47, 63, 80, 95):
                    if previous == now == 17:
                        a(b"V", host_input=True)
                        op = packet(edit + ",i=7", b"ddd\xff" if edit.startswith("a=f") else None)
                        self.assertEqual(a(op)[2], b(op)[2], case)
                    delay = a(b"y" + struct.pack("<I", now - previous), host_input=True)[2]
                    due = b(b"t" + struct.pack("<I", 1000 + now), host_input=True)[2]
                    expected = struct.pack("<I", struct.unpack("<Q", due)[0] - 1000 - now) if due else b""
                    self.assertEqual(delay, expected, (case, previous, now))
                    for ident in (7, 8):
                        self.assertEqual(image(a, ident), image(b, ident), (case, previous, now, ident))
                    previous = now

    def test_version(self):
        with session("ghostty") as b:
            version = b(b"v", host_input=True)[2]
            self.assertEqual(version[:3], bytes([1, 0, 0]))
            self.assertEqual(version[3:].split(b"-")[0], b"1.0.0")

    def test_all_scalar_widths(self):
        checked = 0
        with session("ratty") as a, session("ghostty") as b:
            for start in range(0, 0x110000, 4096):
                query = b"X" + struct.pack("<I", start)
                actual = a(query, host_input=True)[2]
                expected = b(query, host_input=True)[2]
                # Both probes omit the surrogate range in the D000 block.
                self.assertEqual(len(actual), 2048 if start == 0xd000 else 4096)
                self.assertEqual(len(actual), len(expected))
                if actual != expected:
                    for offset, (width, reference) in enumerate(zip(actual, expected)):
                        self.assertEqual(width, reference, f"U+{start + offset:04X}")
                checked += len(actual)
        self.assertEqual(checked, 1_112_064)

    def test_cluster_mode_widths(self):
        # Exercise both ends of each checked-in grapheme property range.
        # The reference determines the cell contents, width, and cursor.
        source = (ROOT / "vt/src/properties.rs").read_text()
        props = source.split("static PROPS:")[1].split("];")[0]
        boundaries = sorted({int(cp, 16) for cp in re.findall(r"0x[0-9a-f]+", props)
                             if int(cp, 16) > 255})
        variants = source.split("static VARIANTS:")[1].split("];")[0]
        bases = [int(cp, 16) for cp in re.findall(r"0x[0-9a-f]+", variants)]
        self.assertEqual((len(boundaries), len(bases)), (1332, 371))
        samples = [prefix + chr(cp) for cp in boundaries for prefix in ("", "a")]
        samples += [chr(cp) + selector for cp in bases for selector in ("\ufe0e", "\ufe0f")]
        with session("ratty", chunk=1) as a, session("ghostty", chunk=1) as b:
            for mode in (b"h", b"l"):
                for text in samples:
                    data = b"\x1b[2J\x1b[H\x1b[?2027" + mode + text.encode()
                    self.assertEqual(a(data)[2], b(data)[2], (mode, ascii(text)))

    def test_grapheme_vectors_on_screen(self):
        # The vector header marks a new input with bit 22. Ignore bit 21,
        # which specifies a Unicode boundary rather than terminal behavior.
        source = (ROOT / "vt/src/breaks.rs").read_text()
        vectors = []
        for value in re.findall(r"0x[0-9a-f]+", source):
            word = int(value, 16)
            if word & 0x400000:
                vectors.append("")
            vectors[-1] += chr(word & 0x1fffff)
        self.assertEqual(len(vectors), 766)
        with session("ratty", chunk=1) as a, session("ghostty", chunk=1) as b:
            b(b"Z", host_input=True)
            for mode in (b"h", b"l"):
                for col in (1, 95, 96):
                    setup = b"\x1bc\x1b[1;%dH\x1b[?2027" % col + mode
                    for text in vectors:
                        data = setup + text.encode() + b"!\x1b[6n"
                        self.assertEqual(a(data)[2], b(data)[2], (mode, col, ascii(text)))

    def test_cluster_checkpoint_splits(self):
        # Include splits inside UTF-8 scalars, between indicators, and on
        # either side of joiners, variation selectors, and emoji tags.
        samples = ("🇹🇼🇯🇵", "🇺🇸🇦", "क्‍ष", "क्षि", "각", "👩🏾‍💻", "👨‍👩‍👧‍👦", "🏳️‍🌈",
                   "🤝🏽", "🫱🏻‍🫲🏿", "🏴\U000e0067\U000e0062\U000e007f", "☝️🏽", "1️⃣", "⌚︎",
                   "❤️‍🔥", "a\u0301\u0327", "🧑‍🦯‍➡️", "👁️‍🗨️")
        checked = 0
        with session("ratty", chunk=1) as a, session("ghostty", chunk=1) as b:
            b(b"Z", host_input=True)
            for mode in (b"h", b"l"):
                for col in (1, 95, 96):
                    setup = b"\x1bc\x1b[1;%dH\x1b[?2027" % col + mode
                    for text in samples:
                        raw = text.encode()
                        for split in range(1, len(raw)):
                            case = (mode, col, ascii(text), split)
                            prefix = setup + raw[:split]
                            suffix = raw[split:] + b"!\x1b[6n"
                            self.assertEqual(a(prefix)[2], b(prefix)[2], case)
                            a(b"V", host_input=True)
                            self.assertEqual(a(suffix)[2], b(suffix)[2], case)
                            checked += 1
        self.assertEqual(checked, 1308)

    def test_cluster_mode_transitions(self):
        for chunk in (1, 7, 16384):
            with session("ratty", chunk=chunk) as a, session("ghostty", chunk=chunk) as b:
                b(b"Z", host_input=True)
                for col in (1, 95, 96):
                    for base, rest in [("❤", "️"), ("⌚", "︎"), ("1", "️⃣"), ("a", "\u200b"),
                                       ("ᄀ", "ᅡᆨ"), ("☝", "️🏽"), ("🏳", "️‍🌈"), ("👩", "🏿‍💻")]:
                        for mode in (b"h", b"l"):
                            setup = b"\x1bc\x1b[1;%dH\x1b[?2027" % col + mode + b"\x1b[?2027s"
                            toggle = b"\x1b[?2027" + (b"l" if mode == b"h" else b"h")
                            for data in (setup + base.encode(), toggle + rest.encode(),
                                         b"\x1b[?2027r\x1b[?2027$p", "́!\x1b[6n".encode()):
                                self.assertEqual(a(data)[2], b(data)[2], (chunk, col, base, mode, data))

    def test_display_width(self):
        with session("ratty", chunk=1) as a, session("ghostty", chunk=1) as b:
            for glyph in ["a", "界", "e\u0301", "가", "☀️", "👩🏾‍💻", "🇹🇼", "🫪"]:
                scalars = [ord(c) for c in glyph + "!"]
                query = b"u" + struct.pack(f"<{len(scalars)}I", *scalars)
                first, count, width = b(query, host_input=True)[2]
                self.assertEqual(count, len(glyph), glyph)
                for text, expected in [(glyph[0], first), (glyph, width)]:
                    raw = b"\x1b[H\x1b[2J" + text.encode()
                    frame = a(raw)[2]
                    self.assertEqual(frame, b(raw)[2], glyph)
                    self.assertEqual(decode(frame)["cursor"][0], expected, text)

    def test_palette_entries(self):
        with session("ratty") as a, session("ghostty") as b:
            for entry, expected in [(b"0=#000000", [0, 0, 0, 0]),
                                    (b"0xff=red", [255, 255, 0, 0]),
                                    (b"0b101=#f34a72", [5, 243, 74, 114]),
                                    (b"0o77=navy", [63, 0, 0, 128])]:
                value = b(b"c" + entry, host_input=True)[2]
                self.assertEqual(value, bytes(expected))
                index, r, g, blue = value
                raw = f"\x1b[H\x1b[38;5;{index};48;2;{r};{g};{blue}mX".encode()
                frame = a(raw)[2]
                self.assertEqual(frame, b(raw)[2])
                rgb = (1 << 24) | int.from_bytes(value[1:], "big")
                self.assertEqual(decode(frame)["cells"][0][2:4], (index, rgb))

    def test_dirty_rows(self):
        with session("ratty") as a, session("ghostty") as b:
            for cols, rows, text in [(8, 5, "a界e\u0301\r\n👩🏾‍💻\r\nlast"),
                                     (5, 4, "\x1b[2;3H!"), (3, 1, "end")]:
                for step in [(cols, rows), text.encode()]:
                    frame = a(step)[2]
                    self.assertEqual(frame, b(step)[2])
                    cells = decode(frame, cols=cols, rows=rows)["cells"]
                    for parity in range(2):
                        expected = bytearray()
                        for y in range(parity, rows, 2):
                            expected.extend(struct.pack("<I", y))
                            for glyph, width, *_ in reversed(cells[y * cols:(y + 1) * cols]):
                                expected.extend(struct.pack("<BI", width, len(glyph)))
                        self.assertEqual(b(bytes([ord("d"), parity]), host_input=True)[2], expected)

    def test_osc(self):
        with session("ratty", chunk=1) as a, session("ghostty", chunk=1) as b:
            for end in [b"\x07", b"\x1b\\"]:
                for body in [b"2;hello", b"7400;ignored", "0;中文;123".encode(),
                             b"7400;" + b"x" * 30, b"2;done"]:
                    value = b(b"o" + end[-1:] + body, host_input=True)[2]
                    raw = b"\x1b]" + body + end
                    frame = a(raw)[2]
                    self.assertEqual(frame, b(raw)[2])
                    if body.startswith(b"7400;"):
                        self.assertEqual(value, (b"+" if len(body) > 24 else b"?") + body[:24])
                        self.assertEqual(decode(frame)["events"], b"")
                    else:
                        self.assertEqual(value, b"T" + body[2:])
                        self.assertEqual(decode(frame)["events"], event(b"T", value[1:]))

    def test_sgr(self):
        with session("ratty") as a, session("ghostty") as b:
            for op, column, palette, direct in [(38, 2, 30, 21), (48, 3, 29, 22)]:
                for code in [0, 1, 15, 16, 127, 255]:
                    for params, tag, color in [([op, 5, code], palette, [code]),
                                               ([op, 2, code, 7, 3], direct, [code, 7, 3])]:
                        raw = b"\x1b[H\x1b[0m\x1b[" + b";".join(str(n).encode() for n in params) + b"mX"
                        parsed = b(b"s" + struct.pack(f"<{len(params)}H", *params), host_input=True)[2]
                        self.assertEqual(parsed, bytes([tag, *color]))
                        frame = a(raw)[2]
                        self.assertEqual(frame, b(raw)[2])
                        value = int.from_bytes(parsed[1:], "big")
                        if len(parsed) == 4:
                            value |= 1 << 24
                        self.assertEqual(decode(frame)["cells"][0][column], value)
            # The standalone parser exposes the unrecognized suffix. The
            # terminal should still apply the preceding bold attribute.
            self.assertEqual(b(struct.pack("<cHH", b"s", 1, 999), host_input=True)[2],
                             bytes([2, 1, 1]))
            raw = b"\x1b[H\x1b[0;1;999mX"
            frame = a(raw)[2]
            self.assertEqual(frame, b(raw)[2])
            self.assertEqual(decode(frame)["cells"][0][5], 1)

    def test_reports(self):
        with session("ratty") as a, session("ghostty") as b:
            for cols, rows, w, h in [(8, 3, 8, 16), (73, 14, 12, 20)]:
                dims = (cols, rows, w, h)
                self.assertEqual(a(dims)[2], b(dims)[2])
                for op, style in [(14, 1), (16, 2), (18, 3), (None, 0)]:
                    raw = b"\x1b[?2048h" if op is None else f"\x1b[{op}t".encode()
                    frame = a(raw)[2]
                    self.assertEqual(frame, b(raw)[2])
                    encoded = b(bytes([122, style]), host_input=True)[2]
                    self.assertTrue(encoded)
                    self.assertEqual(decode(frame, cols=cols, rows=rows)["events"], event(b"P", encoded))
                self.assertEqual(a(b"\x1b[?2048l")[2], b(b"\x1b[?2048l")[2])

    def test_modes(self):
        with session("ratty") as a, session("ghostty") as b:
            for ansi, mode in [(True, 4), (False, 25), (False, 1004), (False, 2004)]:
                prefix = b"\x1b[" + (b"" if ansi else b"?") + str(mode).encode()
                for toggle, state in [(b"h", 1), (b"l", 2)]:
                    raw = prefix + toggle + prefix + b"$p"
                    frame = a(raw)[2]
                    self.assertEqual(frame, b(raw)[2])
                    encoded = b(struct.pack("<cHBB", b"q", mode, ansi, state), host_input=True)[2]
                    self.assertEqual(decode(frame)["events"], event(b"P", encoded))

    def test_screen_wrap(self):
        for mode in (47, 1047, 1049):
            prefix = f"\x1b[?{mode}".encode()
            for primary in (b"123", b"1234"):
                for alternate in (b"\r123", b"\r1234"):
                    with session("ratty") as a, session("ghostty") as b:
                        for raw in [(4, 3), primary, prefix + b"h", alternate, prefix + b"l", b"X"]:
                            self.assertEqual(a(raw)[2], b(raw)[2], (mode, primary, alternate, raw))

    def test_reset(self):
        with session("ratty", 1000) as a, session("ghostty", 1000) as b:
            for raw in [(8, 3), b"abc\r\n" * 6, b"\x1b[?2004h\x1b[31mred"]:
                self.assertEqual(a(raw)[2], b(raw)[2])
            a(b"\x1bc")
            b(b"r", host_input=True)
            self.assertEqual(a(b"new\x1b[?2004$p")[2], b(b"new\x1b[?2004$p")[2])


if __name__ == "__main__":
    unittest.main()
