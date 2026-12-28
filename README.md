# Ratty — Rattle TTY

[![Native Rattle](https://github.com/relationalproof/ratty/actions/workflows/native.yml/badge.svg?branch=main)](https://github.com/relationalproof/ratty/actions/workflows/native.yml)
[![libghostty-vt compatibility](https://github.com/relationalproof/ratty/actions/workflows/compatibility.yml/badge.svg?branch=main)](https://github.com/relationalproof/ratty/actions/workflows/compatibility.yml)
[![Native cross builds](https://github.com/relationalproof/ratty/actions/workflows/cross.yml/badge.svg?branch=main)](https://github.com/relationalproof/ratty/actions/workflows/cross.yml)
[![Portable builds](https://github.com/relationalproof/ratty/actions/workflows/ports.yml/badge.svg?branch=main)](https://github.com/relationalproof/ratty/actions/workflows/ports.yml)
[![Shared source coverage](https://github.com/relationalproof/ratty/actions/workflows/coverage.yml/badge.svg?branch=main)](https://github.com/relationalproof/ratty/actions/workflows/coverage.yml)
[![GitHub release](https://img.shields.io/github/v/release/relationalproof/ratty)](https://github.com/relationalproof/ratty/releases/latest)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue)](LICENSE)

Ratty is a headless terminal emulation engine for [Rattle](https://github.com/relationalproof/rattle). Feed it bytes from a shell or recording and read styled cells, cursor state, scrollback, dirty rows, and ordered events. The host owns the PTY, process, and display.

- Embed `//vt:ratty_vt` or pipe a recording into `//replay:ratty_replay`.
- [Save and restore a session](SNAPSHOT.md) at any consumed byte boundary with the library or replay CLI.
- Resize a terminal while preserving soft wraps, styled text, and cursor positions. Stream Unicode 17 grapheme boundaries across reads.
- Extract text, track selections during reflow, search scrollback in batches, and inspect OSC 8 links and OSC 133 shell regions.
- [Decode and paint Kitty images and Sixel](GRAPHICS.md), advance animations, and [negotiate clipboard transactions](HOST.md#kitty-clipboard-and-graphics).
- Inspect [AnTT proofs for grid, pointer, image, and keyboard operations](experiments/wrap/src/lib.rt), [test coverage](TESTING.md), and [benchmarks against libghostty-vt 1.0.0](bench/README.md).

**v0.35.0 fixes saved cursor placement after shrinking the viewport and processes isolated editor keystrokes between cursor visibility commands in one pass.** Ratty matches libghostty-vt 1.0.0 on 6,141 of 6,144 [named traces](bench/README.md#feature-traces) with the default reader and all 6,144 under the optional Ghostty restore rule. The [three differences](COMPATIBILITY.md#measuring-coverage) involve pending wrap on active, saved and hidden cursors. ABI 1 and snapshot versions 1 through 6 are unchanged.

[Unicode checks](TESTING.md#unicode-conformance) match libghostty-vt 1.0.0 on all 1,112,064 standalone scalar widths and replay 766 segmentation vectors in both display modes at three cursor positions. The probes also compare 1,308 interrupted Unicode sequences before and after a Ratty restore. [AnTT](TESTING.md#native-rattle) checks 275 function contracts. The [hybrid ABI 1 libraries](CROSS.md#hybrid-abi-1-libraries) use 250 native Rattle operations on Linux x86-64, Windows x86-64, and Apple Silicon.

The [reference tests](COMPATIBILITY.md) directly reference all 214 public libghostty-vt functions across native and WebAssembly builds. This measures API use. The feature matrix describes the behavior tested for each feature and the remaining limits.

Download [ABI 1](BINDINGS.md) for Linux x86-64, Linux ARM64, Apple Silicon macOS, or Windows x86-64. Try the [WebAssembly terminal](BINDINGS.md#webassembly-and-webgl-2) in a browser or run a shell with the [interactive GTK terminal](BINDINGS.md#interactive-desktop-terminal).

The native API has a [documented core](ABI.md#compatibility-contract). Ratty matched libghostty-vt 1.0.0 in [3,371 fixed cases](bench/compatibility.json), [138,120 input events](bench/input_counts.json), [182 graphics sessions](bench/graphics.json), 8,192 generated VT sessions, and 1,024 interactive sessions in routine CI. The [feature matrix](COMPATIBILITY.md) lists the tested behavior, host responsibilities, and known gaps.

## Quick start

Use an empty parent directory on x86-64 Linux with Bash, Git, curl, tar, GNU coreutils, Python 3.11 or later, and a C/C++ build toolchain. Run these commands to build the tagged release.

```sh
git clone --branch v0.35.0 https://github.com/relationalproof/ratty.git
cd ratty
./tools/bootstrap.sh
./check.sh
printf 'abcd\033[31mX\033[0m\r\nOK' | bazel-bin/replay/ratty_replay 4 3
```

The first four characters fill the row. The color change preserves the pending wrap, so the next character starts a new row.

```text
abcd
X
OK
```

The [bootstrap script](tools/bootstrap.sh) checks out [Rattle](https://github.com/relationalproof/rattle/tree/5584ef617bb750a2ec46247d2822e75f1314264c) and [rattle-osc7501 v0.9.0](https://github.com/RattleNative/rattle-osc7501/tree/v0.9.0) in `../rattle` and `../osc7501`. It verifies the pinned [prebuilt compiler](https://github.com/Abreto/rattle-prebuilt/releases/tag/build-3237c1496) and Bazel 9.3.1 using SHA-256. Existing checkouts must match the pinned revisions. The first build checks the standard library and can take several minutes.

For development, clone the default branch. Set `BAZEL` to use another Bazel executable or `BAZEL_JOBS` to limit concurrent build actions. A checkout with the sibling dependencies and tools already in place can run `./check.sh` directly.

The replay command takes optional positional arguments in order, with defaults of 80 columns, 24 rows, 16,384 bytes per read, and 1,000 history lines. Read sizes range from 1 to 65,536. It prints the final viewport, strips trailing spaces on each row, and includes a final newline. Input ending inside a sequence leaves that sequence incomplete. Exit codes are 0 for success, 1 for I/O failure, and 2 for invalid arguments or invalid snapshot data. See [replay checkpoints](SNAPSHOT.md#replay-cli) for `--snapshot` and `--restore`. Use `--dump` only with a binary consumer such as [the replay tests](tests/replay.py).

## Embed the library

A sibling consumer can add the following declarations to its root `MODULE.bazel`. Adjust relative paths for a nested checkout. The root module supplies the transitive overrides.

```starlark
bazel_dep(name = "ratty", version = "0.35.0")
bazel_dep(name = "rattle")
bazel_dep(name = "rattle_osc7501", version = "0.9.0")
local_path_override(module_name = "ratty", path = "../ratty")
local_path_override(module_name = "rattle", path = "../rattle/rattle")
local_path_override(module_name = "rattle_osc7501", path = "../osc7501")
```

Add `@ratty//vt:ratty_vt` and `@rattle//library/std` to a Rattle target's dependencies. Also add `@rattle_osc7501//osc7501` if the host encodes capability replies or stores reports. The [replay driver](replay/src/main.rs) is a complete example of a separate consumer.

```rust
use ratty_vt::{Event, Terminal};

let mut term = Terminal::new(80, 24, 1000).unwrap();
let mut bytes = &b"hi\x1b[6n"[..];
let mut events = Vec::new();
while !bytes.is_empty() {
    let consumed = term.feed(bytes);
    events.extend(term.take_events());
    bytes = &bytes[consumed..];
}
assert_eq!(term.cursor().x, 2);
assert_eq!(events, vec![Event::PtyWrite(b"\x1b[1;3R".to_vec())]);
```

- Keep one writer per terminal. `feed` stops when 256 events are pending or a command may exceed that limit. Drain the queue and retry the unconsumed suffix even when the consumed count is zero. A production host should process events as it drains them.
- `viewport()` exposes physical rows and `history()` returns older rows first. `plain_text()` preserves physical line breaks. `take_dirty_rows()` clears row damage. Track `cursor()` separately, including visibility and pending wrap. Coordinates start at zero.
- `Terminal::new` evicts one history row at a time. Use `Terminal::with_history_pages(cols, rows, history_lines, page_rows)` to evict whole pages of a fixed size. For the standard libghostty-vt 1.0.0 layout on x86-64 Linux, use `Terminal::with_ghostty_history(cols, rows, history_lines)`. It recomputes the page size after a width change. A nonzero paged budget holds at least one page. Zero disables scrollback.
- `Row.cells` now uses `Cells` with slice indexing and borrowed iteration. Compact rows store character codes and a local style palette. Each row owns a separate storage allocation so scrolling and height changes can move a small handle while retaining the underlying data. Indexing or iterating over the slice expands that row into owned strings and styles until the next full erase or row reuse. A renderer can call `row.cells.visit(|kind, text, style| { /* draw a cell */ })` to borrow each glyph without expanding compact storage. A text borrow lasts for one callback. Clients that explicitly require `Vec<Cell>` can copy the slice with `row.cells.to_vec()`.
- `PtyWrite` contains the exact reply bytes. Only the host with the active PTY should send them. `ProgramStatus` carries an owned OSC 7501 message and the original terminator. By default, only a bare `?` requests capabilities. The replay CLI calls `set_padded_queries(true)` to accept surrounding whitespace per the shared codec. This host preference survives reset. The host answers queries once and owns the per-pane store. A reset event preserves earlier events in the same batch.
- The remaining events expose bells, titles, working directories, prompt markers, progress, and synchronized output requests. Decide how to handle these in the host. Ratty performs no clipboard access and never launches a process.

### Reading and searching text

```rust
use ratty_vt::{Selection, Terminal, TextPoint};

let mut term = Terminal::new(5, 2, 20).unwrap();
term.feed(b"helloWorld\r\nnext");
let hit = term.search("lowo", 1)[0];
assert_eq!(term.extract(hit).unwrap(), "loWo");
assert_eq!(term.logical_text(), "helloWorld\nnext");
let block = Selection {
    start: TextPoint { row: 0, column: 0 },
    end: TextPoint { row: 1, column: 1 },
    rectangular: true,
};
assert_eq!(term.extract(block).unwrap(), "he\nWo");
```

Selections use inclusive, zero-based cell positions in the active history followed by the viewport. Use [`select_word(point)` or `select_word_between(start, end)`](HOST.md) for word selection across soft wraps. Use `select_line(point)` for a soft-wrapped line or `select_all()` for the retained text. Both trim outer spaces and tabs and return an optional range. Use `set_selection(Some(hit))` to track endpoints on the active screen. Resolve them with `selection()` after scrolling or resizing. Losing either endpoint invalidates the selection. Use `set_selection(None)` to clear it. For large histories, `start_search(needle, limit)` creates a reader that borrows the terminal. Call `advance(rows)` to collect each batch until `finished()` returns true. Search returns overlapping matches in reading order and folds ASCII case. A partial grapheme match selects the whole glyph. [Host integration](HOST.md#annotations-and-clipboard) covers link targets, prompt markers, and clipboard approval.

### Encoding host input

Feed application output before encoding the next input event. The terminal uses the active screen's keyboard flags and the negotiated modes. Send each nonempty result to the PTY once.

```rust
use ratty_vt::{Terminal, input::{Key, KeyEvent}};

let mut term = Terminal::new(80, 24, 0).unwrap();
term.feed(b"\x1b[?1;1004;2004h");
assert_eq!(term.encode_key(KeyEvent::press(Key::ARROW_UP, "")), b"\x1bOA");
assert_eq!(term.encode_focus(true), b"\x1b[I");
assert_eq!(term.encode_paste(b"hi"), b"\x1b[200~hi\x1b[201~");
```

See [host input](HOST.md#encoding-input) for keyboard layouts, Kitty events, pointer tracking, and paste confirmation.

### Resize and PTY ownership

Call `resize_with_pixels(cols, rows, cell_width, cell_height)` when the host learns the cell size. The last two arguments are pixels per cell. `resize(cols, rows)` reuses the previous metrics or assumes zero until the host supplies them. Both methods return false without changing state for zero dimensions, an excessive cell budget, or insufficient space for pending events. Drain events before retrying a valid request. Read the accepted size with `dimensions()`.

A grid change dirties the full viewport and resets the scrolling margins. The parser retains partial sequences. When autowrap is enabled, primary text and history reflow across soft wraps. Hard line breaks, printed spaces, styles, and wide pairs survive where they fit. The alternate screen clips or pads rows. A resize ends synchronized output and emits an in-band size report if mode 2048 is active. Drain events after both writes and resizes.

The host updates the kernel PTY size and writes each reply to the master once. The [live test host](bench/negotiation.py) demonstrates this with a raw PTY and Neovim. The replay CLI leaves PTY ownership to its caller.

### Unicode boundaries and width

Use `ratty_vt::codepoint_width(ch)` for a single Unicode scalar. Read the resulting cells to measure terminal output because presentation selectors and cluster mode can change how scalars share columns.

`GraphemeState::new()` starts a Unicode 17.0 default extended grapheme stream. Pass each decoded scalar to `push(ch)`. A true result marks a break before that scalar. Retain the state across input chunks. The end of the stream always closes the last cluster. The segmenter uses constant space.

Terminal display also depends on mode 2027, cell width, and available storage. For example, the Unicode Prepend rule joins U+0600 and ASCII A in the boundary API. The terminal stores Latin-1 characters in separate cells after Prepend to match libghostty-vt. See [Unicode verification](TESTING.md#unicode-conformance) for the boundary tests and display limits.

## Changes for v0.25.0 callers

ABI 1 retains all 23 symbols. Negotiate [snapshot version 6](SNAPSHOT.md#migrating-between-releases) before transferring a session. The writer selects an older format when the cursor and cells are enough to recover the last printed base scalar. If the destination cannot accept the session, keep the source running.

The default restore preserves the next wrap as if the session had continued uninterrupted. Use `Terminal::restore_with_ghostty_wrap(image, limit)` to clear pending wraps away from the last column on restore. This option accepts Ratty snapshots only.

## Changes for v0.20.0 callers

When the built-in graphics engine receives a direct Kitty command, drain events after the ESC byte of the terminating ESC `\` pair, even if the final backslash will arrive in a later feed. The new timing also affects the call that reports added history rows. [External image sources](GRAPHICS.md) still require authorization in the call that supplies the backslash. ABI 1 and snapshot versions 1 through 5 are unchanged.

## Changes for v0.19.0 callers

The maximum snapshot reader version is now **5**. Automatic Kitty placement IDs can be nonzero and can overlap named IDs. Use an explicit nonzero `p` to address a placement by ID. [Negotiate the destination version](SNAPSHOT.md#migrating-between-releases) before transferring sessions. A deletion can raise the required version even if the screen is empty. The public ABI 1 symbol list is unchanged.

## Changes for v0.17.0 callers

ABI 1 keeps its 23 symbols. The [snapshot reader](SNAPSHOT.md#migrating-between-releases) accepts versions 1 through 5. A session with completed Kitty loops needs at least version 4. Negotiate the destination reader version before migration. A tick can change the required version even if the visible pixels stay the same.

## Changes for v0.12.0 callers

The C header remains compatible. Use `Cells::compact_snapshot()` to retain a compact row and `matches_compact` to check a later frame without expanding either row. Compare wrap flags separately. A screen switch can now carry a pending wrap to the next printable character. See the [host guide](HOST.md) for primary screen access and tracking history additions.

## Changes for v0.9.0 callers

ABI 1 keeps its 23 symbols and reads older snapshots. Individual cell reads now preserve compact rows. Native callers can use `row.cells.read(x, &mut buffer)` with a four-byte UTF-8 buffer. All four language bindings retain their original feed, resize, text, events, and snapshot calls. See the [API guide](BINDINGS.md#binding-operations) for additions.

## Changes for v0.8.0 callers

ABI 1 and the snapshot reader remain compatible. Use [incremental texture updates](ABI.md#incremental-texture-updates) to reuse a surface and upload changed regions. The [engine migration experiment](COMPATIBILITY.md#switching-engines-at-the-probe-boundary) compares both engines after restoring their own snapshots.

## Changes for v0.7.0 callers

Existing native callers can keep their terminal construction and feed loops. Use [snapshot negotiation](SNAPSHOT.md#migrating-between-releases) before sending a session to an older reader. New selection methods report drag direction, normalize endpoints, and test membership. `Cells::is_plain_blank()` allows renderers to reuse empty rows. `Cells::visit_runs()` passes a repeat count with each borrowed cell so a renderer can batch repeated glyphs without expanding a compact row. Shrinking a viewport can now retire background-only rows below the cursor, including rows whose last text disappears when the alternate screen narrows.

The [C and C++ example](abi/example.c) links against `libratty.so.1`. The [test guide](TESTING.md#million-session-endurance-run) covers one million differential sessions and long-running PTY and image checks.

### Changes for v0.6.0 callers

Use [`ImageSurface`](GRAPHICS.md#incremental-repainting) to retain an image layer across frames. The existing `paint_images` method remains available for full composition. Kitty retransmission begins replacing the old resource at the first chunk. Relative placement deletion follows the parent chain. Sixel color changes persist across packets and can produce [version 3 snapshots](SNAPSHOT.md).

### Changes for v0.5.0 callers

Handle `KittyOperation::Alias` in exhaustive matches or use `clipboard::Transactions` to assemble authorized writes. Raw graphics delivery remains available. Choose `set_image_limit(bytes)` to let Ratty decode and store images. The reader accepts snapshot versions 1 through 5.

### Changes for v0.4.0 callers

Update exhaustive matches for `Event::KittyClipboard` and `Event::Graphics`. Each requires a [host opt-in](HOST.md#annotations-and-clipboard). Create annotations with `Annotation::default()` and assign `link` and `semantic` afterward. Tracked endpoint metadata is private. Check `dimensions()` after processing DECCOLM when mode 40 is active. A pending wrap can occur at a horizontal margin inside the grid.

### Changes for v0.3.0 callers

`Cell` now has an `annotation` field. Use `Annotation::default()` for unmarked cell literals. Update exhaustive event matches for `Event::Clipboard`. The existing `Cells::visit` callback keeps its original arguments. Use indexing to inspect annotations. Host approval is required before acting on clipboard events.

## Scope and limits

| Area | Current behavior |
| --- | --- |
| Parser | Incremental UTF-8 and seven-bit escapes. CSI accepts up to 128 payload bytes and 32 parameters. OSC, DCS queries, and raw graphics packets accept up to 4,096 payload bytes. Built-in graphics allow up to 8 MiB per DCS or APC packet. SOS and PM are opaque. |
| Reports | Device attributes and status, DEC mode queries, cell and viewport size reports (CSI 14/16/18 t and mode 2048), and per-screen Kitty keyboard flags. DCS supports DECRQSS for SGR, vertical and horizontal margins, and cursor shape plus a subset of XTGETTCAP with up to 256 requested names. Some mode switches only track negotiation state. |
| Screen | CR, LF, BS, HT, cursor positioning, save and restore, delayed wrap, erase, character and line insertion and deletion, reverse index, explicit scrolling, origin mode, vertical and horizontal margins, 80/132-column switching, custom tabs, insert and newline modes, reverse wrap, and DEC modes 47, 1047, 1048, and 1049. |
| Storage | Nonzero u16 dimensions. The primary viewport and configured history together may cover up to 1,048,576 cells. The alternate viewport is separate and has no history. The limit counts cells, not heap bytes. |
| Style | ANSI and bright colors, 256-color and RGB SGR, text attributes, overline, underline variants, and underline color. |
| Text | Unicode 17.0 extended grapheme boundaries, Unicode 17.0 width tables, wide-cell pairs, margin padding, and emoji presentation selectors. A cluster stores at most 128 UTF-8 bytes. Excess marks are ignored. A two-column glyph on a one-column screen becomes U+FFFD. |

The host owns text rendering, clipboard authorization, and selection gestures. The project does not provide Ghostty's C ABI. [Rattle is a research preview](https://github.com/relationalproof/rattle#security-considerations). Use trusted local inputs for these experiments.

## Tests and verification

The [compatibility workflow](.github/workflows/compatibility.yml) runs the public probes on every push to main and every pull request. From the quick start checkout, install Rust with rustup and run the same checks locally. Install tmux, less, and fzf for the live TUI tests. The reference build requires xz and libpng development files and verifies the public libghostty-vt source, dependency bundle, Zig, Neovim, and libsixel archives by SHA-256.

```sh
rustup toolchain install 1.99.1 --profile minimal
RUSTUP_TOOLCHAIN=1.99.1 ./check.sh --reference --strict --fuzz
```

Use `--reference` for the CLI comparison, `--strict` for full frames, input encoding, and live PTY tests, or `--fuzz` for indexed sessions and automatic failure reduction. Add `--coverage` for shared source coverage or `--frames` for strict checks plus offscreen rendering. See [test dependencies and replay instructions](TESTING.md), [performance results](bench/README.md), and the [host integration guide](HOST.md).

## License

Ratty is available under the [Apache License 2.0](LICENSE). The generated Unicode tables and test vectors include data covered by the [Unicode license](UNICODE-LICENSE.txt).
