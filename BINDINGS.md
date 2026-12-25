# Embedding Ratty

The [portable workflow](.github/workflows/ports.yml) compiles the same VT sources with rustc 1.99.1. The [native Rattle build](README.md#quick-start) runs separately on x86-64 Linux and checks the AnTT contracts. The public libghostty-vt comparison also runs on x86-64 Linux.

| Release file | Platform | Checks |
| --- | --- | --- |
| `ratty-abi1-linux-x86_64.tar.gz` | Ubuntu 24.04 x86-64 | C, C++, Rust, Python, Go, PTY |
| `ratty-abi1-rattle-linux-x86_64.tar.gz` | Ubuntu 24.04 x86-64, [experimental hosted Rattle](ABI.md#hosted-rattle-on-linux-x86-64) | Same binding checks and 5,000 snapshot handoffs |
| `ratty-abi1-linux-aarch64.tar.gz` | Ubuntu 24.04 ARM64 | Same native binding checks |
| `ratty-abi1-macos-arm64.tar.gz` | macOS 26 Apple Silicon | Same native binding checks |
| `ratty-abi1-windows-x86_64.tar.gz` | Windows Server 2025 x86-64 preview | C, Python, ConPTY |
| `ratty-abi1-hybrid-linux-x86_64.tar.gz` | Ubuntu 24.04 x86-64, [hybrid preview](CROSS.md#hybrid-abi-1-libraries) | VT, C, C++, Python input |
| `ratty-abi1-hybrid-macos-arm64.tar.gz` | macOS 26 Apple Silicon, hybrid preview | VT, C, C++, Python input |
| `ratty-abi1-hybrid-windows-x86_64.tar.gz` | Windows Server 2025 x86-64, hybrid preview | VT, C, Python input |
| `ratty-wasm.tar.gz` | WebAssembly, wasm32 | Node, Python exchange, Chrome with WebGL 2 |

Download the [release](https://github.com/relationalproof/ratty/releases/tag/v0.27.0) for prebuilt libraries. The Rust, Python, and Go packages are source directories in the tagged checkout. All four bindings cover the 23 functions in ABI 1. The [RattleNative replay packages](CROSS.md) run as separate programs.

## Windows preview

The [portable workflow](.github/workflows/ports.yml) publishes a `port-windows-2025` artifact with the tested DLL, import library, and header. The [Windows build guide](ABI.md#windows-x86-64-preview) describes the toolchain and C example. Set `RATTY_LIBRARY` to the absolute DLL path before launching Python.

To repeat the Windows tests, use 64-bit CPython 3.11 or later from the checkout root in PowerShell. The pinned pywinpty wheels are used only by the live ConPTY test.

```powershell
python -m pip install --only-binary=:all: --require-hashes -r tests/windows-requirements.txt
$env:PYTHONPATH = (Resolve-Path bindings/python).Path
python -B bindings/python/test_ratty.py
python -B tests/live_pty.py
python -B bench/cross_input.py --abi
```

The Windows preview covers C and Python. The interactive GTK example and POSIX shell viewer require Unix.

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

[Node tests](bindings/js/test.mjs) check snapshot versions 1 to 6 and compressed images. Version 4 checks animation progress. Version 5 compares the next automatic placement allocation with an uninterrupted native session. Version 6 resumes REP after cursor movement and checks negotiation with older readers. The [cross-platform test](wasm/exchange.py) sends an incomplete UTF-8 scalar and queued response from Python to JavaScript, then returns an incomplete CSI to Python. The [browser test](wasm/browser.py) uses SwiftShader and reads pixels after a partial upload and erasure. The loopback server waits up to 60 seconds for the page to report its pixel comparisons, including the complete RGBA refresh. This checks WebGL behavior without measuring physical GPU speed.

## Binding operations

The [symbol check](bindings/check_api.py) compares source references against the ABI 1 export list. Each binding also runs behavioral tests with real library calls. This measures API availability separately from libghostty-vt compatibility. Use the numeric constants and action conventions in [ABI.md](ABI.md#display-and-input). Coordinates are zero-based. A negative cell row reads scrollback.

| Operation | Rust | Python | Go | JavaScript |
| --- | --- | --- | --- | --- |
| Versions | `abi_version`, `reader_version` | `ABI_VERSION`, `READER_VERSION` | `ABIVersion`, `ReaderVersion` | `Terminal.abiVersion`, `Terminal.readerVersion` |
| Lifecycle | `new`, `restore`, Drop | Constructor, `restore`, `close` | `New`, `Restore`, `Close` | Constructor, `restore`, `close` |
| Snapshot negotiation | `snapshot_for` | `snapshot(limit, reader)` | `SnapshotFor` | `snapshot(limit, reader)` |
| Stream | `feed`, `events`, `resize` | Same | `Feed`, `Events`, `Resize` | Same as Rust |
| Screen | `state`, `cell`, `text`, `dirty_rows` | Same | `State`, `Cell`, `Text`, `DirtyRows` | `state`, `cell`, `text`, `dirtyRows` |
| Host input | `key`, `mouse`, `focus`, `paste_check`, `paste` | Same | `Key`, `Mouse`, `Focus`, `PasteCheck`, `Paste` | `key`, `mouse`, `focus`, `pasteCheck`, `paste` |
| Images | `image_limit`, `tick`, `paint`, `repaint`, `drop_surface` | Same | `ImageLimit`, `Tick`, `Paint`, `Repaint`, `DropSurface` | `imageLimit`, `tick`, `paint`, `repaint`, `dropSurface` |

The native wrappers return the complete owned pixel buffer, stride, and damage rectangles for each repaint. JavaScript keeps the v0.9.0 array of changed tiles with packed pixel data. Request an inclusive z range when separating image layers. Check the result of the paste safety call and ask the user for confirmation before sending flagged bytes.

## Interactive desktop terminal

The [GTK 4 example](examples/desktop.py) runs one local command or the user's shell. It requires the native Python binding, PyGObject, GTK 4, Pango, and Cairo. On Ubuntu 24.04, after building the native bindings, use a desktop session and the following commands.

```sh
sudo apt-get install python3-gi-cairo gir1.2-gtk-4.0 fonts-dejavu-core
export RATTY_LIBRARY="$PWD/build/abi/libratty.so.1"
export PYTHONPATH="$PWD/bindings/python"
/usr/bin/python3 examples/desktop.py
```

Pass a program and arguments after the script name to launch it directly. Use Shift and the mouse wheel for local scrollback when a TUI captures the mouse. Drag with Shift to select, press Ctrl+Shift+C to copy and Ctrl+Shift+V to paste. The viewer asks before a flagged paste and ignores application clipboard requests. Resize updates both the terminal and the kernel PTY. Closing the window closes the master and sends the child SIGHUP if it is still running.

The viewer uses a fixed 10 by 20 pixel grid, up to 400 columns, 200 rows and 1,500 history rows. It draws the image layer behind styled text, uses local keyboard mappings for common keys, and has no IME preedit UI or multi-window session manager. The [desktop tests](examples/test_desktop.py) run under Xvfb with a private clipboard.

## Hardware texture check

On a Linux host with Vulkan and Chromium, run this after `./wasm/check.sh`.

```sh
python3 wasm/browser.py build/wasm/site --hardware --report build/hardware.json
```

This disables Chromium's software rasterizer and checks the reported renderer. It verifies a changed tile, erasure, a fresh full upload after dropping the cache, and the complete 576 by 288 texture against Ratty's CPU pixels. This check measures correctness. The hosted Chrome job uses SwiftShader.
