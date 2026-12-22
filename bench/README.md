# Comparing Ratty and libghostty-vt

Use the same preloaded input and compare the observable state before interpreting speed. The [shared driver](src/driver.rs) builds with both the [Rattle adapter](src/main.rs) and the [Rust adapter](ghost/src/main.rs) for libghostty-vt 1.0.0. Batch throughput uses preloaded streams. The separate latency suite also sends real keystrokes to a Neovim PTY.

## Reproduce the comparison

Start in the Ratty root with the [usual prerequisites](../README.md) and a sibling Duvy checkout at `../duvy`. The adapters need Duvy's `crates/vt`, Cargo, Rust 1.96 or newer, and Zig 0.17.x. The comparison suite also reads Duvy's local `rattle/bench/compare.py` and replay fixtures. The Duvy experiment may be absent in a release checkout. Use Python 3.11 or later on Linux for PTY window sizing. The live editor tests use Neovim 0.12.6 with mode 2048 support.

```sh
./bench/build.sh
python3 -B bench/test_bench.py
python3 -B bench/test_pty.py
python3 -B bench/verify.py --editor --json build/comparison.json
python3 -B bench/measure.py --cpu 6 --json build/large.json
python3 -B bench/measure.py --cpu 6 --chunk 64 --json build/small.json
python3 -B bench/measure.py --cpu 6 --history 1000 --json build/history-large.json
python3 -B bench/measure.py --cpu 6 --history 1000 --chunk 64 --json build/history-small.json
```

Omit `--cpu 6` to use the first CPU allowed by the current process. A first Cargo build can download the Ghostty source and dependency archives. The Duvy build script also accepts `DUVY_VT_SOURCE_DIR` and `DUVY_VT_DEPS_DIR` pointing to previously unpacked libghostty-vt 1.0.0 archives. Use the same values on subsequent builds. The recorded run used those local archives, Rattle 5584ef617, Duvy 54a9cbb with local experiment files, rustc 1.99.1, and Zig 0.17.1. Ratty uses whole-program O3 with fallback disabled. Ghostty uses the Duvy release bindings, Zig ReleaseFast, SIMD enabled, and the default baseline CPU target.

## Compatibility on December 21, 2026

[verify.py](verify.py) replays each input with 1-byte, 7-byte, and 16 KiB writes on each engine. A change caused by splitting the same stream fails immediately. Across engines it compares the full cursor position even when hidden, visibility, pending wrap, active screen, history length, soft wraps, grapheme bytes, cell widths, foreground, background, underline color and type, and individual style flags. It compares ordered bell, title, working directory, progress, synchronized output, OSC 7501 status, and PTY reply events including the reply bytes. The Ratty adapter plays the host role for capability queries. It encodes one response with default capabilities and the original terminator.

Run `./check.sh --coverage --reference --strict` to include both reference checks, the optimized probe tests, live negotiation, and a fresh Neovim recording. The [strict report](compatibility.json) records 1,472/1,472 matches. Verification rejects missing groups, changed case counts, and **any** discrepancy. Standalone verification without `--editor` checks the 1,469 non-editor cases.

| Input group | Matched |
| --- | ---: |
| Duvy suite | 36/36 |
| Focused edge cases | 9/9 |
| Intermediate prefixes of one mixed stream | 10/10 |
| Disable and reenable autowrap | 1/1 |
| Terminal-facing OSC 7501 fixtures | 139/139 |
| State queries and margin cases | 12/12 |
| Deterministic mixed streams, 64 lines each | 16/16 |
| Line edits, scrolling, and reverse index | 90/90 |
| Relative cursor movement and margins | 35/35 |
| Origin mode, cursor saves, and reports | 10/10 |
| Wide runs across wrap and style boundaries | 21/21 |
| Grapheme display and presentation | 20/20 |
| Prepend display with Latin-1 and other bases | 18/18 |
| Resizes, cursor restoration, and reflow | 169/169 |
| Unicode resize round trips with history | 300/300 |
| Same Unicode inputs without history | 300/300 |
| Standard history pages at widths 1 through 255 | 255/255 |
| Resize with populated history | 20/20 |
| Scrollback eviction boundaries | 5/5 |
| Directory, progress, and synchronized output | 3/3 |
| Neovim 0.12.6 open, edit, and scroll | 3/3 |

[The capture](nvim_capture.py) starts Neovim with a temporary home and a generated buffer. It replays cumulative output at three checkpoints. Each checkpoint includes the same startup queries. Both engines returned 16 replies totaling 293 bytes in this recording. The recording leaves replies unsent so both probes see identical input.

The probes distinguish a printed space from an untouched blank. They compare every retained history cell and wrap flag in chronological order, using grid references on the Ghostty side. They omit clipboard and semantic prompt events. These results cover the listed streams. Unicode segmentation has a [separate conformance suite](../TESTING.md#unicode-conformance). The display tests cover the boundary between Prepend and Latin-1, including a split across writes.

### Resize and reflow

Run `python3 -B bench/geometry.py` to isolate [the geometry checks](geometry.py). They compare the entire frame and event trace after each fragment and each resize. For the two large scrollback groups the driver splits the input inside each probe and extracts one frame per operation. This avoids serializing thousands of full history frames per case. Each probe starts at 96 × 26. The frame protocol reserves a length of 0xffffffff for four little-endian u16 values giving columns, rows, cell width, and cell height. Two-element tuples default to 10 × 21 pixels per cell. Cursor coordinates in this probe use one byte, so the Python driver limits both dimensions to 255.

The 169 geometry cases include 69 scripted sequences and 100 seeded round trips. They cover hard breaks, pending wrap, printed spaces, alternate-screen clipping, margins, partial parser input, saved cursors, style, one-column grids, and synchronized output. Another 300 seeded sequences mix wide glyphs, emoji, combining marks, and spaces. Each runs with 1,000 history rows and again with none. This catches a first visible row that continues a line whose beginning was discarded.

### Bidirectional PTY negotiation

[The host](negotiation.py) sends only validated PTY reply records back to a local master. It queues partial writes, updates the kernel window size, and collects output until the pending writes drain and the PTY goes quiet. The default checkpoint allows five seconds and 1 MiB of combined input, output, and replies. The host restores the master's original blocking mode on exit.

[Four tests](test_pty.py) run separately from the 1,472 cases. The raw slave verifies the bytes it receives, including mode 2048 resize reports, device and cursor status, keyboard flags, OSC 7501, and DCS queries. The editor test runs a separate Neovim process for each engine. It checks actual edits and redraws, ordered events, replies, and final cells after startup, editing, scrolling, shrinking to 78 × 20, and growing to 103 × 32. It permits different PTY read boundaries. Neovim's follow-up `Ms` query tests terminfo reporting without accessing a clipboard.

### Matching scrollback eviction

The reference removes complete pages. The Ratty probe uses `Terminal::with_ghostty_history` to model standard libghostty-vt 1.0.0 pages on x86-64 Linux. The [budget calculation](../vt/src/history.rs) fits the largest number of rows whose headers and cells occupy at most 46,450 eight-byte units. The header region rounds up to a multiple of 16 units. Resizing recomputes the page size from the original line budget. A nonzero budget holds at least one page.

At 96 columns, adding the 1,001st scrollback row removes 478 rows and leaves 523. Five numbered streams check the actual retained cells before and after two evictions. The width sweep crosses a page boundary at every width supported by the probe with a one-line budget. Twenty additional sequences resize populated history at a 1,000-line budget and keep scrolling after resizing back. Other builds, widths above 255, and pages split by resource pressure require separate validation. The default `Terminal::new` keeps an exact line limit.

## Interactive and frame latency

The latency, throughput, and memory results below were recorded on December 20, 2026, before the resize and Unicode changes. The latency workload keeps the original one-way replay protocol. Live negotiation has its own correctness tests.

Use Linux with Neovim, Fontconfig, Pycairo, PyGObject, Pango, and the PangoCairo introspection bindings. The tests run without a display server.

```sh
./check.sh --coverage --reference --frames
python3 -B bench/latency.py --cpu 6 --runs 6 --json build/latency.json
```

The [latency harness](latency.py) starts a separate persistent probe for each engine and alternates which engine runs first. Both probes keep state between updates. Each frame contains the complete 96 × 26 viewport and events for one write, with scrollback disabled. Ghostty reuses its render state and iterators. Ratty visits individual cells. The Python host reuses a decoded row only after comparing the complete encoded row. The [common CPU renderer](raster.py) repaints changed rows and cursor positions into a 960 × 546 Cairo image with Pango glyph layouts. After timing, the harness compares SHA-256 digests of every input, frame, and pixel buffer against the first trial, including warmup frames.

The live test types into a fresh `nvim --clean` in insert mode. The timer starts before writing one key to the PTY. The harness reads through Neovim's cursor-show sequence, feeds the update, decodes the frame, and stops after Cairo flushes the surface. It checks the resulting cursor and typed character. A missing cursor-show sequence raises a timeout. This boundary depends on Neovim's output behavior. The three replay tests start immediately before sending precomputed bytes to the probe. All totals include IPC and Python decoding. Extraction includes serializing the viewport in the probe. The renderer is a test fixture with simplified decorations and a fixed palette. These measurements exclude GPU presentation, compositor scheduling, and physical display latency.

Each replay workload has 192 measured frames per engine. The Neovim run has 252 measured keys per engine, including backspace and Enter. Each of six trials discards the first update. Times below are in microseconds. P50 is the median and P95 uses nearest rank across pooled samples. The [raw latency record](results/2026-12-20-frames/latency.json) includes separate feed, extraction, paint, and total intervals, plus font and package versions.

| Workload | Ratty extraction P50 | Ghostty extraction P50 | Ratty total P50 / P95 | Ghostty total P50 / P95 |
| --- | ---: | ---: | ---: | ---: |
| Progress redraw | 19.56 | 59.26 | 172.58 / 197.39 | 207.21 / 224.78 |
| Log scroll | 21.28 | 68.87 | 1,671.60 / 1,708.39 | 1,710.94 / 1,737.49 |
| CJK scroll | 21.20 | 65.35 | 1,058.07 / 1,069.75 | 1,098.91 / 1,118.78 |
| Live Neovim | 20.10 | 61.23 | 153.83 / 191.78 | 191.37 / 229.55 |

Full-screen painting dominates log and CJK updates. The Neovim median improved by about 20% in this local setup. The comparison covers the two adapters and the common host. A different rendering backend or PTY workload can change the outcome.

## Parse and event throughput

Ratty led in all 24 comparisons on an AMD Ryzen AI Max+ 395 with Linux x86-64. The tables show median MiB/s. Each ratio divides Ratty throughput by Ghostty throughput using unrounded measurements. The records below use the same probe binaries as the latency measurements. The original [16 KiB baseline](results/2026-12-20-16384.json) and [64-byte baseline](results/2026-12-20-64.json) predate the compatibility fixes and optimizations.

Both subprocesses inherited affinity to logical CPU 6. Each run used a fresh 96 × 26 terminal and about 4 MiB of complete repeated patterns. One warmup preceded seven measured samples per engine, alternating which engine ran first. The harness rejects inconsistent output, differing cells or events, and history over budget. It also checks the complete history of the last pane in the memory test.

Timing covers feeding preloaded data and collecting events. It excludes terminal creation, frame extraction, serialization, and display. Ratty stores scalar values, width markers, and row-local style indices compactly. Indexing, slice iteration, or complex edits can expand a row into owned cells. The frame adapter uses `Cells::visit` to read compact or expanded rows without changing their representation. The results describe headless ingestion on this machine. Applications reading cells frequently should measure their own frame latency.

### With scrollback disabled

See the [16 KiB samples](results/2026-12-20-frames/optimized-16384.json) and [64-byte samples](results/2026-12-20-frames/optimized-64.json) for every input hash, executable hash, elapsed time, and retained row count.

| Workload | Ratty 16 KiB | Ghostty 16 KiB | Ratio | Ratty 64 B | Ghostty 64 B | Ratio |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Continuous ASCII | 4,987.3 | 2,237.2 | 2.23× | 2,174.6 | 1,498.4 | 1.45× |
| Log lines | 2,942.2 | 1,535.5 | 1.92× | 1,379.6 | 1,032.3 | 1.34× |
| CJK with color | 833.3 | 278.7 | 2.99× | 561.4 | 232.5 | 2.41× |
| Progress redraw | 797.2 | 381.0 | 2.09× | 648.1 | 332.3 | 1.95× |
| Short lines | 273.7 | 151.9 | 1.80× | 244.0 | 147.6 | 1.65× |
| RGB and bold | 452.5 | 243.7 | 1.86× | 362.2 | 231.7 | 1.56× |

### With a 1,000-row history budget

See the [16 KiB samples](results/2026-12-20-frames/history-16384.json) and [64-byte samples](results/2026-12-20-frames/history-64.json) for every input hash, executable hash, elapsed time, and retained row count.

| Workload | Ratty 16 KiB | Ghostty 16 KiB | Ratio | Ratty 64 B | Ghostty 64 B | Ratio |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Continuous ASCII | 3,682.2 | 910.3 | 4.05× | 1,887.1 | 644.1 | 2.93× |
| Log lines | 2,316.8 | 530.9 | 4.36× | 1,221.0 | 412.9 | 2.96× |
| CJK with color | 757.9 | 216.2 | 3.51× | 529.0 | 179.5 | 2.95× |
| Progress redraw | 810.4 | 379.6 | 2.13× | 639.3 | 331.9 | 1.93× |
| Short lines | 222.4 | 41.9 | 5.31× | 199.4 | 41.4 | 4.82× |
| RGB and bold | 428.3 | 190.0 | 2.25× | 344.9 | 180.6 | 1.91× |

## Private memory

[measure.py](measure.py) samples Linux `Private_Clean + Private_Dirty` from `/proc/PID/smaps_rollup` before constructing 32 panes and after feeding them. The table uses the median increase per pane across three fresh processes from the [16 KiB run](results/2026-12-20-frames/optimized-16384.json). The memory test always uses a 1,000-line budget. The filled case sends each pane 600 deterministic varied lines of 80 ASCII characters plus CR/LF. Both retained 575 rows.

| Workload | Ratty KiB/pane | Ghostty KiB/pane |
| --- | ---: | ---: |
| Empty | 13.75 | 31.00 |
| Filled | 297.50 | 496.00 |

The filled run used about 40% less private memory per pane for Ratty. These counters include allocator behavior and runtime pages. Sampling happens before either probe extracts its frame. Expanding the entire history into owned cells can increase Ratty's memory use substantially.
