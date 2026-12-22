# Comparing Ratty and libghostty-vt

Use the same preloaded input and compare the observable state before interpreting speed. The [shared driver](src/driver.rs) builds with both the [Rattle adapter](src/main.rs) and the [C adapter](ghost/adapter.c) with a [Rust wrapper](ghost/src/main.rs) for libghostty-vt 1.0.0. Batch throughput uses preloaded streams. The separate latency suite also sends real keystrokes to a Neovim PTY.

## Reproduce the comparison

Start in the Ratty root after the [quick start](../README.md#quick-start) on x86-64 Linux. Install xz, tmux, less, and fzf. Use rustup to install Rust 1.99.1. No private repositories, package registries, or host Neovim installation are required for the reference probe. The [build script](../tools/compat.sh) verifies the SHA-256 digest of each download before unpacking it. The build uses the official [libghostty-vt 1.0.0 source](https://release.files.ghostty.org/libghostty-vt/1.0.0/libghostty-vt-1.0.0.tar.gz) and [dependency bundle](https://release.files.ghostty.org/libghostty-vt/1.0.0/libghostty-vt-1.0.0-deps.tar.gz), Zig 0.17.1, and Neovim 0.12.6. Remove the generated `build/public` directory to repeat the download and build from scratch.

```sh
export RUSTUP_TOOLCHAIN=1.99.1
./bench/build.sh
python3 -B bench/test_bench.py
python3 -B bench/inventory.py
python3 -B bench/test_annotations.py
python3 -B bench/test_pty.py
python3 -B bench/input_check.py --json build/input.json
python3 -B bench/test_tui.py
python3 -B bench/verify.py --editor --json build/comparison.json
python3 -B bench/resize_bench.py --cpu 6 --json build/resize.json
python3 -B bench/measure.py --cpu 6 --json build/large.json
python3 -B bench/measure.py --cpu 6 --chunk 64 --json build/small.json
python3 -B bench/measure.py --cpu 6 --history 1000 --json build/history-large.json
python3 -B bench/measure.py --cpu 6 --history 1000 --chunk 64 --json build/history-small.json
```

Omit `--cpu 6` to use the first CPU allowed by the current process. Ratty uses Rattle 5584ef617 with whole-program O3 and fallback disabled. Ghostty uses Zig ReleaseFast, SIMD enabled, and the baseline x86-64 Linux GNU CPU target. Both probes use the same Rust driver. The C adapter sets the same host profile as Ratty, including mode 2027, VT220 attributes with ANSI color and firmware 10, and pixel size reports after the first resize. It reads the viewport through the render state, the rightmost column directly from the grid to catch stale cached spacers, and history through grid references.

## Compatibility in v0.4.0

Run `./check.sh --reference --strict --fuzz` to reproduce the [CI workflow](../.github/workflows/compatibility.yml). The [generator](../TESTING.md#deterministic-differential-fuzzing) exercises 8,192 VT sessions and 1,024 interactive sessions per push. The baseline contains 36 new public cases in place of the former private fixtures.

[verify.py](verify.py) replays each input with 1-byte, 7-byte, and 16 KiB writes on each engine. A change caused by splitting the same stream fails immediately. Across engines it compares the full cursor position even when hidden, visibility, pending wrap, active screen, history length, soft wraps, grapheme bytes, cell widths, foreground, background, underline color and type, and individual style flags. It compares ordered bell, title, working directory, progress, synchronized output, OSC 7501 status, and PTY reply events including the reply bytes. The Ratty adapter plays the host role for capability queries. It encodes one response with default capabilities and the original terminator.

Run `./check.sh --coverage --reference --strict` to include both reference checks, the optimized probe tests, live negotiation, and a fresh Neovim recording. The [strict report](compatibility.json) records 3,157/3,157 matches. Verification rejects missing groups, changed case counts, and **any** discrepancy. Standalone verification without `--editor` checks the 3,154 non-editor cases.

| Input group | Matched |
| --- | ---: |
| [Public baseline](fixtures.py) | 36/36 |
| Focused edge cases | 9/9 |
| Intermediate prefixes of one mixed stream | 10/10 |
| Disable and reenable autowrap | 1/1 |
| Terminal-facing OSC 7501 fixtures | 139/139 |
| State queries and margin cases | 12/12 |
| Late width changes and Unicode boundaries | 80/80 |
| Control transitions, links, and prompts | 12/12 |
| Input modes, keypad, reset, and screen switching | 28/28 |
| Kitty flag and screen transitions | 1,536/1,536 |
| Unicode 17 width additions near margins | 24/24 |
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
| History pages at widths 1 through 257, 320, 384, and 512 | 260/260 |
| Resize with populated history | 20/20 |
| Scrollback eviction boundaries | 5/5 |
| Directory, progress, and synchronized output | 3/3 |
| Neovim 0.12.6 open, edit, and scroll | 3/3 |

[The capture](nvim_capture.py) starts Neovim with a temporary home and a generated buffer. It replays cumulative output at three checkpoints. Each checkpoint includes the same startup queries. Both engines returned 16 replies totaling 293 bytes in this recording. The recording leaves replies unsent so both probes see identical input.

The probes distinguish a printed space from an untouched blank. They compare every retained history cell and wrap flag in chronological order, using grid references on the Ghostty side. [Separate comparisons](test_annotations.py) check OSC 52 requests with a synthetic clipboard, OSC 8 URIs, OSC 133 cell roles and cursor state, formatted selections, and search counts. The probes omit raw prompt event payloads. [The inventory](inventory.json) records the public functions by header and the mode reports from both engines. These results cover the listed streams. Unicode segmentation has a [separate conformance suite](../TESTING.md#unicode-conformance). The display tests cover the boundary between Prepend and Latin-1, including a split across writes.

### Resize and reflow

Run `python3 -B bench/geometry.py` to isolate [the geometry checks](geometry.py). They compare the entire frame and event trace after each fragment and each resize. For the two large scrollback groups the driver splits the input inside each probe and extracts one frame per operation. This avoids serializing thousands of full history frames per case. Each probe starts at 96 × 26. The frame protocol reserves a length of 0xffffffff for four little-endian u16 values giving columns, rows, cell width, and cell height. Two-element tuples default to 10 × 21 pixels per cell. Cursor coordinates use little-endian u16 fields. The Python driver caps requested grid and history dimensions at one million cells and rejects encoded frames larger than 32 MiB. The harness tests both cursor coordinates beyond 255 on a 320 × 260 grid.

The 169 geometry cases include 69 scripted sequences and 100 seeded round trips. They cover hard breaks, pending wrap, printed spaces, alternate-screen clipping, margins, partial parser input, saved cursors, style, one-column grids, and synchronized output. Another 300 seeded sequences mix wide glyphs, emoji, combining marks, and spaces. Each runs with 1,000 history rows and again with none. This catches a first visible row that continues a line whose beginning was discarded.

### Host input

[The input driver](input_check.py) compares [138,120 encoded events](input_counts.json) independently of the fixed frame cases. In an interactive session with `host_input=True`, the driver sets the high bit of the message length for an input request. The payload contains 1 to 4,096 bytes. Each probe returns two zeroed 64-bit timing fields, a little-endian 32-bit length, and the encoded bytes. The [matrix](../COMPATIBILITY.md) lists the covered modes and host responsibilities.

### Bidirectional PTY negotiation

[The host](negotiation.py) sends only validated PTY reply records back to a local master. It queues partial writes, updates the kernel window size, and collects output until the pending writes drain and the PTY goes quiet. The default checkpoint allows five seconds and 1 MiB of combined input, output, and replies. The host restores the master's original blocking mode on exit.

[Five tests](test_pty.py) run separately from the 3,157 cases. The raw slave verifies the bytes it receives, including mode 2048 resize reports, device and cursor status, keyboard flags, OSC 7501, and DCS queries. The editor test runs a separate Neovim process for each engine. It checks actual edits and redraws, ordered events, replies, and final cells after startup, editing, scrolling, shrinking to 78 × 20, and growing to 103 × 32. It permits different PTY read boundaries. Neovim's follow-up `Ms` query tests terminfo reporting without accessing a clipboard.

[Five TUI tests](test_tui.py) also drive Bash Readline, fzf, Neovim, less, and less inside tmux with the negotiated input encoders. The pager tests check visible file contents before and after navigation.

### Matching scrollback eviction

The reference removes complete pages. The Ratty probe uses `Terminal::with_ghostty_history` to model standard libghostty-vt 1.0.0 pages on x86-64 Linux. The [budget calculation](../vt/src/history.rs) fits the largest number of rows whose headers and cells occupy at most 46,450 eight-byte units. The header region rounds up to a multiple of 16 units. Resizing recomputes the page size from the original line budget. A nonzero budget holds at least one page.

At 96 columns, adding the 1,001st scrollback row removes 478 rows and leaves 523. Five numbered streams check the actual retained cells before and after two evictions. The width sweep crosses a page boundary at each sampled width with a one-line budget. Twenty additional sequences resize populated history at a 1,000-line budget and keep scrolling after resizing back. Other builds, unsampled widths, and pages split by resource pressure require separate validation. The default `Terminal::new` keeps an exact line limit.

## Resize latency in v0.4.0

[resize_bench.py](resize_bench.py) runs persistent probes pinned to logical CPU 6 on an AMD Ryzen AI Max+ 395. Each starts at 96 × 26 with a 1,000-line budget. The height cycle uses 16, 40, then 26 rows. All other cycles use 80, 120, then 96 columns. One warmup cycle precedes seven measured cycles. The harness alternates engine order at every resize and compares complete frames, including history, outside the timer.

The table shows median microseconds per resize over 21 samples per engine. Timing includes resizing and draining events. It excludes IPC, frame extraction, and painting. The ratio divides Ghostty time by Ratty time. See the [paired results](results/v0.4.0/resize.json) for release v0.4.0. Timing varied across runs, particularly for height changes. The 10 ns median difference for height alone is too small to establish a consistent lead.

| Workload | Ratty µs | Ghostty µs | Ratio |
| --- | ---: | ---: | ---: |
| Height only | 0.400 | 0.410 | 1.02× |
| 600 hard lines | 25.638 | 103.604 | 4.04× |
| 48,000 continuous ASCII bytes | 22.241 | 83.286 | 3.74× |
| Colored CJK | 13.115 | 72.516 | 5.53× |
| Emoji and combining marks | 42.310 | 178.104 | 4.21× |
| Alternate screen over primary history | 13.555 | 73.087 | 5.39× |

Height changes move rows across the viewport boundary. Intact hard lines keep their storage. Wrapped runs copy compact codes when the palettes agree and both halves of every wide character fit. The fallback handles split pairs, padding, and expanded graphemes.

## Interactive and frame latency

The remaining measurements use the same v0.4.0 probe binaries. The latency workload keeps the original one-way replay protocol. Live negotiation has its own correctness tests.

Use Linux with Fontconfig, Pycairo, PyGObject, Pango, and the PangoCairo introspection bindings. The tests run without a display server.

```sh
./check.sh --coverage --reference --frames
python3 -B bench/latency.py --cpu 6 --runs 6 --json build/latency.json
```

The [latency harness](latency.py) starts a separate persistent probe for each engine and alternates which engine runs first. Both probes keep state between updates. Each frame contains the complete 96 × 26 viewport and events for one write, with scrollback disabled. Ghostty reuses its render state and iterators. Ratty visits individual cells. The Python host reuses a decoded row only after comparing the complete encoded row. The [common CPU renderer](raster.py) repaints changed rows and cursor positions into a 960 × 546 Cairo image with Pango glyph layouts. After timing, the harness compares SHA-256 digests of every input, frame, and pixel buffer against the first trial, including warmup frames.

The live test types into a fresh `nvim --clean` in insert mode. The timer starts before writing one key to the PTY. The harness reads through Neovim's cursor-show sequence, feeds the update, decodes the frame, and stops after Cairo flushes the surface. It checks the resulting cursor and typed character. A missing cursor-show sequence raises a timeout. This boundary depends on Neovim's output behavior. The three replay tests start immediately before sending precomputed bytes to the probe. All totals include IPC and Python decoding. Extraction includes serializing the viewport in the probe. The renderer is a test fixture with simplified decorations and a fixed palette. These measurements exclude GPU presentation, compositor scheduling, and physical display latency.

Each replay workload has 192 measured frames per engine. The Neovim run has 252 measured keys per engine, including backspace and Enter. Each of six trials discards the first update. Times below are in microseconds. P50 is the median and P95 uses nearest rank across pooled samples. The [raw latency record](results/v0.4.0/latency.json) includes separate feed, extraction, paint, and total intervals, plus font and package versions.

| Workload | Ratty extraction P50 | Ghostty extraction P50 | Ratty total P50 / P95 | Ghostty total P50 / P95 |
| --- | ---: | ---: | ---: | ---: |
| Progress redraw | 19.42 | 60.92 | 174.23 / 197.90 | 209.02 / 232.06 |
| Log scroll | 18.64 | 64.47 | 1,681.94 / 1,707.25 | 1,723.32 / 1,750.68 |
| CJK scroll | 18.55 | 63.65 | 1,074.54 / 1,092.46 | 1,115.72 / 1,143.12 |
| Live Neovim | 18.39 | 59.15 | 165.58 / 202.20 | 204.93 / 240.39 |

Full-screen painting dominates log and CJK updates. The Neovim median was about 19% lower for Ratty in this local setup. All four total P95 measurements favored Ratty in this run. The [v0.2.0 run](results/v0.2.0/latency.json) favored Ghostty at P95 for log and CJK scrolling, so the ordering can change across runs. The comparison covers the two adapters and the common host. A different rendering backend or PTY workload can change the outcome.

## Parse and event throughput

Ratty led in all 24 comparisons on an AMD Ryzen AI Max+ 395 with Linux x86-64. The tables show median MiB/s. Each ratio divides Ratty throughput by Ghostty throughput using unrounded measurements. The records below use the same probe binaries as the latency measurements. The original [16 KiB baseline](results/2026-12-20-16384.json) and [64-byte baseline](results/2026-12-20-64.json) predate the compatibility fixes and optimizations.

Both subprocesses inherited affinity to logical CPU 6. Each run used a fresh 96 × 26 terminal and about 4 MiB of complete repeated patterns. One warmup preceded seven measured samples per engine, alternating which engine ran first. The harness rejects inconsistent output, differing cells or events, and history over budget. It also checks the complete history of the last pane in the memory test.

Timing covers feeding preloaded data and collecting events. It excludes terminal creation, frame extraction, serialization, and display. Ratty stores scalar values, width markers, and row-local style indices compactly. Indexing, slice iteration, or complex edits can expand a row into owned cells. The frame adapter uses `Cells::visit` to read compact or expanded rows without changing their representation. The results describe headless ingestion on this machine. Applications reading cells frequently should measure their own frame latency.

### With scrollback disabled

See the [16 KiB samples](results/v0.4.0/throughput-0-16384.json) and [64-byte samples](results/v0.4.0/throughput-0-64.json) for every input hash, executable hash, elapsed time, and retained row count.

| Workload | Ratty 16 KiB | Ghostty 16 KiB | Ratio | Ratty 64 B | Ghostty 64 B | Ratio |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Continuous ASCII | 4,541.1 | 1,613.7 | 2.81× | 2,133.8 | 1,281.4 | 1.67× |
| Log lines | 2,778.5 | 1,182.5 | 2.35× | 1,395.9 | 906.7 | 1.54× |
| CJK with color | 914.6 | 259.8 | 3.52× | 582.1 | 216.5 | 2.69× |
| Progress redraw | 972.7 | 382.4 | 2.54× | 738.2 | 331.4 | 2.23× |
| Short lines | 259.4 | 125.1 | 2.07× | 232.5 | 119.5 | 1.95× |
| RGB and bold | 636.2 | 224.6 | 2.83× | 431.7 | 210.7 | 2.05× |

### With a 1,000-row history budget

See the [16 KiB samples](results/v0.4.0/throughput-1000-16384.json) and [64-byte samples](results/v0.4.0/throughput-1000-64.json) for every input hash, executable hash, elapsed time, and retained row count.

| Workload | Ratty 16 KiB | Ghostty 16 KiB | Ratio | Ratty 64 B | Ghostty 64 B | Ratio |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Continuous ASCII | 3,425.8 | 908.0 | 3.77× | 1,848.6 | 637.1 | 2.90× |
| Log lines | 2,163.6 | 541.3 | 4.00× | 1,202.8 | 417.0 | 2.88× |
| CJK with color | 816.2 | 217.1 | 3.76× | 542.4 | 184.2 | 2.95× |
| Progress redraw | 967.5 | 382.7 | 2.53× | 744.2 | 329.9 | 2.26× |
| Short lines | 204.2 | 42.4 | 4.82× | 184.8 | 41.6 | 4.44× |
| RGB and bold | 572.7 | 189.1 | 3.03× | 402.4 | 182.4 | 2.21× |

## Private memory

[measure.py](measure.py) samples Linux `Private_Clean + Private_Dirty` from `/proc/PID/smaps_rollup` before constructing 32 panes and after feeding them. The table uses the median increase per pane across three fresh processes from the [16 KiB run](results/v0.4.0/throughput-0-16384.json). The memory test always uses a 1,000-line budget. The filled case sends each pane 600 deterministic varied lines of 80 ASCII characters plus CR/LF. Both retained 575 rows.

| Workload | Ratty KiB/pane | Ghostty KiB/pane |
| --- | ---: | ---: |
| Empty | 14.38 | 30.75 |
| Filled | 298.12 | 495.75 |

The filled run used about 40% less private memory per pane for Ratty. These counters include allocator behavior and runtime pages. Sampling happens before either probe extracts its frame. Expanding the entire history into owned cells can increase Ratty's memory use substantially.

## Tracking regressions

The [nightly workflow](../.github/workflows/compatibility.yml) repeats all four ingestion runs on a shared runner. [The comparison](regression.py) validates workload names, input hashes, chunk sizes, and history budgets before comparing each Ratty-to-Ghostty throughput ratio with v0.3.0. The workflow publishes the table in the job summary and retains raw samples and JSON for 14 days. Each row identifies the current and baseline CPUs in JSON.

A ratio below 1 or a relative decline greater than 15% flags a workload for review. Shared-runner timing is advisory. To enforce the same thresholds on a controlled machine, add `--fail`. To select another baseline directory, use `--baseline`. Absolute latency and memory require separate measurements. The [local v0.4.0 report](results/v0.4.0/regression.json) had no review flags.

```sh
python3 -B bench/regression.py bench/results/v0.4.0/throughput-*.json --json build/regression.json
```
