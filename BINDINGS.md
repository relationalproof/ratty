# Embedding Ratty v0.9.0

The [portable workflow](.github/workflows/ports.yml) compiles the same VT sources with rustc 1.99.1. The [native Rattle build](README.md#quick-start) runs separately on x86-64 Linux and checks the AnTT contracts. The public libghostty-vt comparison also runs on x86-64 Linux.

| Release file | Platform | Checks |
| --- | --- | --- |
| `ratty-abi1-linux-x86_64.tar.gz` | Ubuntu 24.04 x86-64 | C, C++, Rust, Python, Go, PTY |
| `ratty-abi1-linux-aarch64.tar.gz` | Ubuntu 24.04 ARM64 | Same native binding checks |
| `ratty-abi1-macos-arm64.tar.gz` | macOS 26 Apple Silicon | Same native binding checks |
| `ratty-wasm.tar.gz` | WebAssembly, wasm32 | Node, Python exchange, Chrome with WebGL 2 |

Download the [release](https://github.com/relationalproof/ratty/releases/tag/v0.9.0) for prebuilt libraries. The Rust, Python, and Go packages are source directories in the tagged checkout. These bindings cover creation, feed, resize, visible text, event batches, snapshots, and restoration. The JavaScript binding adds image limits and texture updates. Use [ABI 1](ABI.md) directly for individual cells and keyboard or mouse encoding.

## Native bindings

Start in a fresh Ratty checkout with Bash, Git, Rust 1.99.1, Cargo, Python 3.11+, Go 1.22+, a C/C++ toolchain, and zlib development files. CI uses Go 1.27.3 on all three hosts. Use the following commands on Linux or macOS.

```sh
export RUSTUP_TOOLCHAIN=1.99.1
./tools/bootstrap.sh --coverage-only
./abi/check.sh
./bindings/check.sh
source abi/platform.sh
export RATTY_LIBRARY="$PWD/build/abi/$library"
export PYTHONPATH="$PWD/bindings/python"
python3 examples/terminal.py python3 examples/query.py </dev/null
```

The last command prints `ab OK` after the child receives the expected cursor position through a real PTY. Run `python3 examples/terminal.py` in an interactive terminal to launch your shell. Type `exit` to finish or press Ctrl+] to send SIGHUP. This [viewer](examples/terminal.py) uses the initial window size, passes input bytes through, and redraws plain viewport text. It omits styles, mouse encoding, and live resize. It forwards PTY writes and ignores other requests, including clipboard operations.

- [Python](bindings/python/ratty.py) loads the library from `RATTY_LIBRARY` or the platform loader. Use a context manager or call `close()`.
- [Rust](bindings/rust/src/lib.rs) links `ratty` through a path dependency on `bindings/rust`. Set `RUSTFLAGS="-L native=$PWD/build/abi -C link-arg=-Wl,-rpath,$PWD/build/abi"` for local development. Dropping the owning terminal frees the handle.
- [Go](bindings/go/ratty.go) uses cgo. Set `CGO_CFLAGS="-I$PWD/build/abi"` and `CGO_LDFLAGS="-L$PWD/build/abi -Wl,-rpath,$PWD/build/abi"` from the checkout root. Use a local module replacement pointing to `bindings/go`. Call `defer term.Close()` after a successful constructor. Copies share the same session.

All bindings copy returned data. A feed can stop early when the event queue fills. Advance by the returned **byte** count, drain the events, and retry the remaining bytes. Restore only trusted snapshots. A successful restore owns an independent session.

```python
from ratty import Terminal, pty_replies

with Terminal(80, 24) as term:
    data = b"ab\x1b[6n"
    while data:
        data = data[term.feed(data):]
        for reply in pty_replies(term.events()):
            print(repr(reply))
```

## WebAssembly and WebGL 2

To try the prebuilt demo, extract the Wasm archive and run `python3 -m http.server 8000 --bind 127.0.0.1` in the extracted directory. Open [demo.html](http://127.0.0.1:8000/demo.html). Enter text or use `/tile` and `/clear`. The page echoes locally. It combines a plain text viewport with the RGBA image layer, without launching a shell.

To rebuild, complete the native steps above and install Node.js 22+ and Chrome or Chromium. Cargo fetches the two locked dependencies for bounded zlib decoding. The build omits optional serde derives in the generated OSC model. The module has no host imports or WASI dependency.

```sh
rustup target add wasm32-unknown-unknown
./wasm/check.sh
python3 -m http.server 8000 --bind 127.0.0.1 --directory build/wasm/site
```

```js
import {loadRatty} from "./ratty.mjs";

const Terminal = await loadRatty(await (await fetch("./ratty.wasm")).arrayBuffer());
const t = new Terminal(80, 24);
try {
  t.feed("hello\r\nworld");
  console.log(t.text());
} finally {
  t.close();
}
```

Use a Uint8Array for retryable input. The [bridge](bindings/js/ratty.mjs) reacquires memory views after Wasm calls and copies only damaged rectangles for `repaint(width, height)`. Each result has `x`, `y`, `width`, `height`, and tightly packed straight-alpha RGBA8 `pixels`. Call `dropSurface()` after losing a texture. A Wasm trap requires discarding the instance and all its sessions.

[Node tests](bindings/js/test.mjs) check snapshot versions 1 to 3 and compressed images. The [cross-platform test](wasm/exchange.py) sends an incomplete UTF-8 scalar and queued response from Python to JavaScript, then returns an incomplete CSI to Python. The [browser test](wasm/browser.py) uses SwiftShader and reads pixels after a partial upload and erasure. It checks WebGL behavior without measuring physical GPU speed.
