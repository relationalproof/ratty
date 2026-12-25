"""Round trip live Python ABI sessions through the JavaScript binding."""
import subprocess
from ratty import Terminal, pty_replies

with Terminal(12, 3, 4) as source:
    source.feed(b"ab\x1b[6n\xe7")
    state = source.snapshot(65536)
result = subprocess.run(["node", "wasm/exchange.mjs"], input=state, stdout=subprocess.PIPE, check=True)
with Terminal.restore(result.stdout) as target:
    target.feed(b"6n")
    if target.text() != "ab界\n\n":
        raise SystemExit("Cross-platform UTF-8 state changed")
    if list(pty_replies(target.events())) != [b"\x1b[1;3R", b"\x1b[1;5R"]:
        raise SystemExit("Cross-platform PTY state changed")
print("Native to Wasm to native session passed")

# Recreate the v4 fixture independently on the native side. The browser
# binding advances the second loop and sends its final frame back.
with Terminal(8, 2) as source:
    source.image_limit(4096)
    for cmd in (b"a=T,i=7,C=1,s=1,v=1;AQIDBA==", b"a=f,i=7,s=1,v=1,z=10;/////w==",
                b"a=a,i=7,r=1,z=10,s=3,v=3"):
        source.feed(b"\x1b_G" + cmd + b"\x1b\\")
    if not source.tick(10) or not source.tick(10):
        raise SystemExit("Expected one complete animation loop")
    source.events()
    source.feed(b"ab\x07\x1b[6n\xe7")
    state = source.snapshot(65536)
    with open("tests/fixtures/terminal-v4.bin", "rb") as fixture:
        if state != fixture.read():
            raise SystemExit("Unexpected animation snapshot")
result = subprocess.run(["node", "wasm/exchange.mjs"], input=state, stdout=subprocess.PIPE, check=True)
with Terminal.restore(result.stdout) as target:
    target.feed(b"6n")
    if target.text() != "ab界\n" or target.tick(10):
        raise SystemExit("Animation budget or split input changed across hosts")
    target.feed(b"\x1b_Ga=a,i=7,s=3;\x1b\\")
    if not target.tick(0):
        raise SystemExit("Playback did not restart")
print("Native to Wasm to native animation passed")

# Deletion leaves a gap before the first surviving automatic placement.
# Compare the next allocation with a native continuation byte for byte.
with Terminal(8, 2) as source:
    source.image_limit(4096)
    for cmd in (b"a=T,i=7,C=1,s=1,v=1;AQIDBA==", b"a=d,d=i,i=7", b"a=p,i=7,C=1"):
        source.feed(b"\x1b_G" + cmd + b"\x1b\\")
    source.events()
    source.feed(b"ab\x07\x1b[6n\xe7")
    state = source.snapshot(65536)
    with open("tests/fixtures/terminal-v5.bin", "rb") as fixture:
        if state != fixture.read():
            raise SystemExit("Unexpected placement snapshot")
    source.feed(b"\x95\x8c\x1b_Ga=p,i=7,C=1\x1b\\\x1b[")
    expected = source.snapshot(65536)
result = subprocess.run(["node", "wasm/exchange.mjs"], input=state, stdout=subprocess.PIPE, check=True)
if result.stdout != expected:
    raise SystemExit("Automatic placement allocation changed in Wasm")
with Terminal.restore(result.stdout) as target:
    target.feed(b"6n")
    if target.text() != "ab界\n" or target.state().placements != 2:
        raise SystemExit("Placement or split input changed across hosts")
print("Native to Wasm to native placements passed")

with Terminal(8, 2, 4) as source:
    source.feed(b"ab\x1b[2;1H\x1b[2")
    state = source.snapshot(65536)
    if source.state().snapshot_version != 6:
        raise SystemExit("Expected a displaced repeat register")
    source.feed(b"b\x1b[1;1H\x1b[")
    expected = source.snapshot(65536)
result = subprocess.run(["node", "wasm/exchange.mjs"], input=state, stdout=subprocess.PIPE, check=True)
if result.stdout != expected:
    raise SystemExit("Displaced repeat state changed in Wasm")
with Terminal.restore(result.stdout) as target:
    target.feed(b"2b")
    if target.text() != "bb\nbb":
        raise SystemExit("Repeat source changed across hosts")
print("Native to Wasm to native repeat register passed")
