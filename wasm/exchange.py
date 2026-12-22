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
