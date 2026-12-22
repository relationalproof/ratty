"""Inspect the public edge cases with additional write boundaries."""
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "bench"))
from fixtures import EDGES
from verify import compare

if __name__ == "__main__":
    failed = False
    for name, data in EDGES.items():
        diff = compare(data, (1, 2, 7, 16, 95, len(data)))
        print(name, diff or "matched")
        failed |= bool(diff)
    raise SystemExit(failed)
