"""Exchange replay snapshots between native builds, including parser and image state."""
import argparse
import struct
from pathlib import Path

from replay import run
from placement_cases import placements


def cases():
    # Move the first checkpoint across every byte of a single stream.
    stream = ("A界e\u0301👩🏾‍💻\x1b[?1049hALT\x1b[?1049l\x1b[>1u"
              "\x1b]8;;https://example.com\x1b\\link\x1b]8;;\a\x1bP$qm\x1b\\").encode()
    for i in range(len(stream) + 1):
        yield f"text-{i}", 1, stream[:i], stream[i:], b"\x1b[<u\x1b[6n"
    yield "history", 1, b"012345678\r\n" * 20, b"\x1b[?2048h\x1b[?2026h", b"next\r\n"
    yield "status", 1, b"\x1b]7501;state=blocked\a\x1b[6n", b"\x1b]7501;state=", b"done\a"
    yield "kitty", 2, b"\x1b_Ga=T,i=7,f=24,s=2,v=1,m=1;/wAA\x1b\\", b"\x1b_Gm=0;AP8A\x1b", b"\\"
    yield "zlib", 2, b"\x1b_Ga=T,i=7,f=24,s=2,v=1,o=z;eJz7", b"z8DA8J8BAAf+Af8=\x1b\\", b"Z"
    yield "sixel", 3, b"\x1bPq#1;2;0;100;0~\x1b\\", b"\x1bPq#1!", b"2~\x1b\\"
    # Replay has no clock. Start from a live animation after one loop,
    # then finish the split UTF-8 scalar and a control across hosts.
    image = (Path(__file__).parent / "fixtures/terminal-v4.bin").read_bytes()
    yield "loops", 4, struct.pack("<IBQ", len(image), 0, 0) + image, b"\x95\x8c\x1b_Ga=a,i=7,v=", b"4;\x1b\\"

    # The first automatic placement was deleted. Add another one after
    # transferring the screen, then complete a split delete on the origin.
    image = (Path(__file__).parent / "fixtures/terminal-v5.bin").read_bytes()
    yield "placements", 5, struct.pack("<IBQ", len(image), 0, 0) + image, (
        b"\x95\x8c\x1b_Ga=p,i=7,C=1\x1b\\\x1b_Ga=d,d=i,i="
    ), b"7\x1b\\"

    for name, prefix, body, tail in placements():
        yield name, 5, prefix, body, tail

    for mode in (47, 1047, 1049):
        prefix = b"x\r\n" * 9 + f"\x1b[?{mode}h\x1b[Halt".encode()
        yield f"hidden-{mode}", 1, prefix, b"more", f"\x1b[?{mode}l\x1b[6n".encode()

    # The destination receives the placement without pixel metrics.
    # Check the same cursor and pending query after a second handoff.
    for name, options in [("natural", ""), ("columns", ",c=2"), ("rectangle", ",c=2,r=2")]:
        cmd = f"\x1b_Ga=T,i=7,s=1,v=1,X=3,Y=4{options};/wAA/w==\x1b\\".encode()
        yield f"deferred-{name}", 2, b"ab" + cmd, b"Z\x1b[", b"6n"

    for rows in (63, 64, 129):
        yield f"damage-{rows}", 1, b"\x1b[64;130r\x1b[130;1H\n", (
            f"\x1b[{rows};1Hlast\x1b[4:3;58:2::1:".encode()
        ), b"2:3mX\x1b[6n"

    yield "ascii-pages", 1, b"ascii\r\n" * 260, b"\x1b[3J\x1b[4:", b"3mX\x1b[6n"
    yield "repeat", 1, b"abcd\x1b[2", b"b\xe7\x95\x8c\x1b[", b"2b\x1b[6n"
    yield "repeat-moved", 1, b"ab\x1b[2;1H\x1b[2", b"b\x1b[H", b"\x1b[b"
    yield "repeat-wide", 2, "一二三\r\n".encode(), b"\x1b[2", b"b"
    yield "query-end", 1, b"\x1bP+q5463;", b"524742\x1a\x1bP$q", b"m\x18Z"


def same(name, actual, expected):
    if actual != expected:
        raise AssertionError(f"{name} differs ({len(actual)} vs. {len(expected)} bytes)")


def exchange(action, directory, abi=False):
    if abi:
        from abi_checkpoints import handoff
    if action == "send":
        directory.mkdir(parents=True, exist_ok=True)
    for count, (name, version, prefix, body, tail) in enumerate(cases(), 1):
        start = directory / f"{name}.start"
        reply = directory / f"{name}.reply"
        flags = [] if version == 1 else ["--image-limit", 65536]
        if name in ("loops", "placements"):
            first = run(prefix, "--restore", "--snapshot")
            same(name + " initial encoding", first, prefix)
        else:
            height = 130 if name.startswith("damage-") else 3
            first = run(prefix, "--snapshot", *flags, 8, height, 1, 5)
        # A screen change or cursor motion can separate REP from its source.
        displaced = name in {"history", "ascii-pages", "deferred-rectangle", "repeat-moved", "repeat-wide"}
        if name.startswith("text-"):
            split = int(name.split("-")[1])
            displaced = split == 30 or 41 <= split <= 72
        expected = 6 if displaced else version
        same(name + " version", first[21:23], expected.to_bytes(2, "little"))
        if displaced:
            same(name + " base version", first[23:25], version.to_bytes(2, "little"))
        if action == "send":
            start.write_bytes(first)
            continue

        size = (12, 4) if version > 1 else (5 + count % 6, 2 + count % 4)
        if name.startswith("hidden-"):
            size = (8, 6)
        if name.startswith("damage-"):
            size = (8, int(name.split("-")[1]))
        args = "--restore", "--resize", *size
        if action == "reply":
            received = start.read_bytes()
            same(name + " outbound snapshot", received, first)
            resumed = run(received + body, *args, "--snapshot")
            if abi:
                # The shared library receives the same incoming bytes as the
                # native executable. Return the library's result to Linux.
                _, returned = handoff(received, size, body)
                same(name + " ABI continuation", returned, resumed)
                resumed = returned
            reply.write_bytes(resumed)
            continue

        received = reply.read_bytes()
        same(name + " return snapshot", received, run(first + body, *args, "--snapshot"))
        # The control continues without a second checkpoint, including inside ST.
        final = run(received + tail, "--restore", "--snapshot")
        same(name + " final snapshot", final, run(first + body + tail, *args, "--snapshot"))
        same(name + " dump", run(received + tail, "--restore", "--dump"),
             run(first + body + tail, *args, "--dump"))
        if name in ("kitty", "zlib") and bytes.fromhex("ff0000ff00ff00ff") not in final:
            raise AssertionError(f"{name} lost the decoded red and green pixels")
    if abi:
        print(f"{count} ABI continuations matched native replay")
    print(f"{action}: {count} replay snapshots across versions 1 through 6")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("send", "reply", "check"))
    parser.add_argument("directory", type=Path)
    parser.add_argument("--abi", action="store_true",
                        help="Compare native replay with ABI 1 on the receiving host.")
    args = parser.parse_args()
    if args.abi and args.action != "reply":
        parser.error("--abi requires reply")
    exchange(args.action, args.directory, args.abi)
