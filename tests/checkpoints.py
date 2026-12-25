"""Exercise deterministic checkpoint splits in separate replay processes."""
import argparse
from random import Random

from replay import run

ATOMS = [
    b"\x1b[b", b"\x1b[3b", b"X\r\n\x1b[2b",
    b"\x1b[?69h", b"\x1b[2;4s", b"\x1b[?69l", b"\x1b[?6h", b"\x1b[?6l",
    b"\x1b[?7l", b"\x1b[?7h", b"\x1b[?1049h", b"\x1b[?1049l", b"\x1b[?47h",
    b"\x1b[?47l", b"\x1b[?69s", b"\x1b[?69r", b"\x1b[2;3r", b"\x1b[3;4H",
    b"\x1b[2L", b"\x1b[M", b"\x1b[P", b"\x1b[X", b"\x1b[2@", b"\x1b[?5h",
    b"\x1b[6n", b"\r\n", b"\t", b"\x1bM", b"\x1b7", b"\x1b8", b"abcd",
    b"01234567\r\n" * 3, "界".encode(), "👩‍💻😍".encode(), "❤️".encode(),
    b"\x1b]133;B\a", b"\x1b]8;;https://example.com\a", b"\x1b]8;;\a",
    b"\x1b[>1u", b"\x1b[<u", b"\x1b[38;5;212m", b"\x1bP$qm\x1b\\", b"\x1b]52;c;?\a",
]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--cases", type=int, default=512)
    parser.add_argument("--seed", type=int, default=20261222)
    args = parser.parse_args()
    if args.cases < 1:
        parser.error("Expected a positive case count")
    rng = Random(args.seed)
    for index in range(args.cases):
        data = b"".join(rng.choices(ATOMS, k=60))
        cut = rng.randint(0, len(data))
        dims = rng.randint(1, 10), rng.randint(1, 5), 16384, rng.choice([0, 1, 10])
        try:
            expected = run(data, "--dump", *dims)
            frame = run(data[:cut], "--snapshot", *dims)
            actual = run(frame + data[cut:], "--restore", "--dump")
            if expected != actual:
                raise AssertionError("Resumed replay differs from uninterrupted replay")
        except Exception:
            print(f"seed={args.seed} index={index} cut={cut} dims={dims} hex={data.hex()}")
            raise
    print(f"{args.cases} cross-process checkpoints matched (seed {args.seed})")


if __name__ == "__main__":
    main()
