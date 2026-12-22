"""Test child for the PTY viewer. Require a round trip through the terminal."""
import os
import select
import tty

tty.setraw(0)
os.write(1, b"ab\x1b[6n")
reply = b""
while len(reply) < 6 and select.select([0], [], [], 3)[0]:
    data = os.read(0, 6)
    if not data:
        break
    reply += data
if reply != b"\x1b[1;3R":
    raise SystemExit("Missing cursor position")
os.write(1, b" OK")
