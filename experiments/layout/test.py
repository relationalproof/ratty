"""Load the native library and check the C calling convention on each host."""
import ctypes
from pathlib import Path
import random
import sys
import unittest


class Layout(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        library = {"linux": "libratty_layout.so", "win32": "ratty_layout.dll",
                   "darwin": "libratty_layout.dylib"}[sys.platform]
        cls.lib = ctypes.CDLL(str(Path("build/cross", library).resolve()))

    def check(self, name, bits, arity, expected):
        scalar = getattr(ctypes, f"c_uint{bits}")
        function = getattr(self.lib, "ratty_layout_" + name)
        function.argtypes = [scalar] * arity
        function.restype = scalar
        top = (1 << bits) - 1
        edges = [0, 1, 2, top // 2, top // 2 + 1, top - 1, top]
        rng = random.Random(7501)
        for i in range(8192):
            if i < len(edges) ** arity:
                args = tuple(edges[i // len(edges) ** j % len(edges)] for j in range(arity))
            else:
                args = tuple(rng.getrandbits(bits) for _ in range(arity))
            self.assertEqual(function(*args), expected(*args), (name, args))

    def test_grid(self):
        self.check("clamp_cursor", 16, 2, lambda x, cols: max(0, min(x, cols - 1)))
        self.check("reflow_span", 16, 2, min)
        self.check("resize_row", 64, 3, lambda y, first, rows: max(0, min(y - first, rows - 1)))

    def test_graphics(self):
        self.check("image_budget", 64, 2, lambda limit, used: max(0, limit - used))
        self.check("clipped_span", 32, 3, lambda x, n, width: max(0, min(n, width - x)))


if __name__ == "__main__":
    unittest.main()
