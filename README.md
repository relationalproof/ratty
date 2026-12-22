# Ratty — Rattle TTY

Ratty is an experimental virtual terminal for Rattle. Feed it bytes from a shell or a recording and read styled cells, cursor state, scrollback, dirty rows, and ordered events. The library runs without a window or PTY. A host such as [Duvy](DUVY-HANDOFF.md) owns the processes, I/O, and user interface.

The public library is `//vt:ratty_vt`. The headless executable is `//replay:ratty_replay`. Both build with Rattle. The optional comparison suite runs [libghostty-vt](https://lib.ghostty.org/vt/index.html) 1.0.0 in a separate process.

## Quick start

Use x86-64 Linux, Bash, Python 3, and Bazel 9.3.1. [MODULE.bazel](MODULE.bazel) expects two sibling checkouts. The tested revisions are [Rattle 5584ef617](https://github.com/relationalproof/rattle/tree/5584ef617bb750a2ec46247d2822e75f1314264c) and [rattle-osc7501 3926598](https://github.com/RattleNative/rattle-osc7501/tree/3926598341a20f80d7e3ab186081e452f63cffd4). Local overrides use the files on disk.

```text
Projects/
  rattle/rattle/build/    rattle and bazel executables
  osc7501/                rattle_osc7501 module, version 0.9.0
  ratty/                  this project
```

[Bootstrap Rattle](../rattle/rattle/README.md) once. From the Ratty directory, run the following commands. Set `BAZEL` to use a different Bazel executable. The first build checks the standard library and can take several minutes.

```sh
./check.sh
printf 'abcd\033[31mX\033[0m\r\nOK' | bazel-bin/replay/ratty_replay 4 3
```

The first four characters fill the row. The color change preserves the pending wrap, so the next character starts a new row.

```text
abcd
X
OK
```

The command takes optional positional arguments in order, with defaults of 80 columns, 24 rows, 16,384 bytes per read, and 1,000 history lines. Read sizes range from 1 to 65,536. It prints the final viewport, strips trailing spaces on each row, and includes a final newline. Input ending inside a sequence leaves that sequence incomplete. Exit codes are 0 for success, 1 for I/O failure, and 2 for invalid arguments. Use `--dump` only with a binary consumer such as [the replay tests](tests/replay.py).

## Embed the library

A sibling consumer can add the following declarations to its root `MODULE.bazel`. Adjust relative paths for a nested checkout. The root module supplies the transitive overrides.

```starlark
bazel_dep(name = "ratty")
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
- `Row.cells` now uses `Cells` with slice indexing and borrowed iteration. Compact rows store character codes and a local style palette. Indexing or iterating over the slice expands that row into owned strings and styles until the next full erase or row reuse. A renderer can call `row.cells.visit(|kind, text, style| { /* draw a cell */ })` to borrow each glyph without expanding compact storage. A text borrow lasts for one callback. Clients that explicitly require `Vec<Cell>` can copy the slice with `row.cells.to_vec()`.
- `PtyWrite` contains the exact reply bytes. Only the host with the active PTY should send them. `ProgramStatus` carries an owned OSC 7501 message and the original terminator. By default, only a bare `?` requests capabilities. The replay CLI calls `set_padded_queries(true)` to accept surrounding whitespace per the shared codec. This host preference survives reset. The host answers queries once and owns the per-pane store. A reset event preserves earlier events in the same batch.
- The remaining events expose bells, titles, working directories, prompt markers, progress, and synchronized output requests. Decide how to handle these in the host. Ratty performs no clipboard access and never launches a process.

### Resize and PTY ownership

Call `resize_with_pixels(cols, rows, cell_width, cell_height)` when the host learns the cell size. The last two arguments are pixels per cell. `resize(cols, rows)` reuses the previous metrics or assumes zero until the host supplies them. Both methods return false without changing state for zero dimensions, an excessive cell budget, or insufficient space for pending events. Drain events before retrying a valid request. Read the accepted size with `dimensions()`.

A grid change dirties the full viewport and resets the scrolling margins. The parser retains partial sequences. When autowrap is enabled, primary text and history reflow across soft wraps. Hard line breaks, printed spaces, styles, and wide pairs survive where they fit. The alternate screen clips or pads rows. A resize ends synchronized output and emits an in-band size report if mode 2048 is active. Drain events after both writes and resizes.

The host updates the kernel PTY size and writes each reply to the master once. The [live test host](bench/negotiation.py) demonstrates this with a raw PTY and Neovim. The replay CLI leaves PTY ownership to its caller.

### Unicode boundaries

`GraphemeState::new()` starts a Unicode 17.0 default extended grapheme stream. Pass each decoded scalar to `push(ch)`. A true result marks a break before that scalar. Retain the state across input chunks. The end of the stream always closes the last cluster. The segmenter uses constant space.

Terminal display also depends on mode 2027, cell width, and available storage. For example, the Unicode Prepend rule joins U+0600 and ASCII A in the boundary API. The terminal stores Latin-1 characters in separate cells after Prepend to match libghostty-vt. See [Unicode verification](TESTING.md#unicode-conformance) for the boundary tests and display limits.

## Scope and limits

| Area | Current behavior |
| --- | --- |
| Parser | Incremental UTF-8 and seven-bit escapes. CSI accepts up to 128 payload bytes and 32 parameters. OSC and DCS accept up to 4,096 payload bytes. APC, SOS, and PM are opaque. |
| Reports | Device attributes and status, DEC mode queries, cell and viewport size reports (CSI 14/16/18 t and mode 2048), and per-screen Kitty keyboard flags. DCS supports DECRQSS for SGR, vertical margins, and cursor shape plus a subset of XTGETTCAP with up to 256 requested names. Some mode switches only track negotiation state. These reports do not implement host input encoding. |
| Screen | CR, LF, BS, HT, cursor positioning, save and restore, delayed wrap, erase, character and line insertion and deletion, reverse index, explicit scrolling, origin mode, scrolling margins, and the 1049 alternate screen. |
| Storage | Nonzero u16 dimensions. The primary viewport and configured history together may cover up to 1,048,576 cells. The alternate viewport is separate and has no history. The limit counts cells, not heap bytes. |
| Style | ANSI and bright colors, 256-color and RGB SGR, text attributes, overline, underline variants, and underline color. |
| Text | Unicode 17.0 extended grapheme boundaries, Unicode 16.0 width tables, wide-cell pairs, margin padding, and emoji presentation selectors. A cluster stores at most 128 UTF-8 bytes. Excess marks are ignored. A two-column glyph on a one-column screen becomes U+FFFD. |

Versioned restore, keyboard and mouse encoding, graphics, selection, and a live Duvy adapter remain future work. The project does not provide Ghostty's C ABI. [Rattle is a research preview](https://github.com/relationalproof/rattle#security-considerations). Use trusted local inputs for these experiments.

## Tests and verification

```sh
./check.sh                         # Native build, cursor and VT tests, CLI integration
./check.sh --coverage              # Also measure shared-source coverage
./check.sh --coverage --reference  # Also run the original Duvy reference suite
./check.sh --coverage --reference --strict  # Include exact probes and live PTY negotiation
./check.sh --coverage --reference --frames  # Also test offscreen drawing and live PTY input
```

See [verification details](TESTING.md) for dependencies, measured coverage, and what the comparisons establish. The [Duvy handoff](DUVY-HANDOFF.md) records consumer requirements and historical data from a separate prototype.

For a stricter comparison, see [libghostty-vt compatibility and benchmarks](bench/README.md). The paired probes check exact reply bytes and individual styles, then measure throughput and memory. A shared offscreen renderer measures frame latency.
