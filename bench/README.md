# Comparing Ratty and libghostty-vt

Use the same preloaded input and compare the observable state before interpreting speed. The [shared driver](src/driver.rs) builds with both the [Rattle adapter](src/main.rs) and the [Rust adapter](ghost/src/main.rs) for libghostty-vt 1.0.0. No window, daemon, or live PTY participates in the timed loop.

## Reproduce the comparison

Start in the Ratty root with the [usual prerequisites](../README.md) and a sibling Duvy checkout at `../duvy`. The adapters need Duvy's `crates/vt`, Cargo, Rust 1.96 or newer, and Zig 0.17.x. The comparison suite also reads Duvy's local `rattle/bench/compare.py` and replay fixtures. The Duvy experiment may be absent in a release checkout. Use Neovim for the optional editor recording.

```sh
./bench/build.sh
python3 -B bench/test_bench.py
python3 -B bench/verify.py --editor --json build/comparison.json
python3 -B bench/measure.py --cpu 6 --json build/large.json
python3 -B bench/measure.py --cpu 6 --chunk 64 --json build/small.json
python3 -B bench/measure.py --cpu 6 --history 1000 --json build/history-large.json
python3 -B bench/measure.py --cpu 6 --history 1000 --chunk 64 --json build/history-small.json
```

Omit `--cpu 6` to use the first CPU allowed by the current process. A first Cargo build can download the Ghostty source and dependency archives. The Duvy build script also accepts `DUVY_VT_SOURCE_DIR` and `DUVY_VT_DEPS_DIR` pointing to previously unpacked libghostty-vt 1.0.0 archives. Use the same values on subsequent builds. The recorded run used those local archives, Rattle 5584ef617, Duvy 54a9cbb with local experiment files, rustc 1.99.1, and Zig 0.17.1. Ratty uses whole-program O3 with fallback disabled. Ghostty uses the Duvy release bindings, Zig ReleaseFast, SIMD enabled, and the default baseline CPU target.

## Compatibility on December 20, 2026

[verify.py](verify.py) replays each input with 1-byte, 7-byte, and 16 KiB writes on each engine. A change caused by splitting the same stream fails immediately. Across engines it compares the full cursor position even when hidden, visibility, pending wrap, active screen, history length, soft wraps, grapheme bytes, cell widths, foreground, background, underline color and type, and individual style flags. It compares ordered bell, title, working directory, progress, synchronized output, OSC 7501 status, and PTY reply events including the reply bytes. The Ratty adapter plays the host role for capability queries. It encodes one response with default capabilities and the original terminator.

Run `./check.sh --coverage --reference --strict` to include both reference checks, the optimized probe tests, and a fresh Neovim recording. The [strict report](compatibility.json) records 234/234 matches. Verification rejects missing groups, changed case counts, and **any** discrepancy. Standalone verification without `--editor` checks the 231 non-editor cases.

| Input group | Matched |
| --- | ---: |
| Duvy suite | 36/36 |
| Focused edge cases | 9/9 |
| Intermediate prefixes of one mixed stream | 10/10 |
| Disable and reenable autowrap | 1/1 |
| Terminal-facing OSC 7501 fixtures | 139/139 |
| State queries and margin cases | 12/12 |
| Deterministic mixed streams, 64 lines each | 16/16 |
| Scrollback eviction boundaries | 5/5 |
| Directory, progress, and synchronized output | 3/3 |
| Neovim 0.12.6 open, edit, and scroll | 3/3 |

[The capture](nvim_capture.py) starts Neovim with a temporary home and a generated buffer. It replays cumulative output at three checkpoints. Each checkpoint includes the same startup queries. Both engines returned 16 replies totaling 293 bytes in this recording. No replies go back to the editor during capture, so interactive negotiation remains untested.

The probes distinguish a printed space from an untouched blank. They compare every retained history cell and wrap flag in chronological order, using grid references on the Ghostty side. They omit clipboard and semantic prompt events. They do not establish complete VT, Unicode, input encoding, resize, or snapshot compatibility.

### Matching scrollback eviction

The reference removes complete pages. With this 96-column build of libghostty-vt 1.0.0, adding the 1,001st scrollback row removes 478 rows and leaves 523. The Ratty probe configures `Terminal::with_history_pages` with that measured page size. Five numbered streams check the actual retained cells before and after two evictions and after further scrolling. The default `Terminal::new` keeps an exact line limit, so its scrollback diverges after the first eviction. Other widths, builds, and dynamically split pages require separate validation.

## Parse and event throughput

Ratty led in all 24 comparisons on an AMD Ryzen AI Max+ 395 with Linux x86-64. The tables show median MiB/s. Each ratio divides Ratty throughput by Ghostty throughput using unrounded measurements. The original [16 KiB baseline](results/2026-12-20-16384.json) and [64-byte baseline](results/2026-12-20-64.json) predate the compatibility fixes and optimizations.

Both subprocesses inherited affinity to logical CPU 6. Each run used a fresh 96 × 26 terminal and about 4 MiB of complete repeated patterns. One warmup preceded seven measured samples per engine, alternating which engine ran first. The harness rejects inconsistent output, differing cells or events, and history over budget. It also checks the complete history of the last pane in the memory test.

Timing covers feeding preloaded data and collecting events. It excludes terminal creation, frame extraction, serialization, and display. Ratty stores scalar values, width markers, and row-local style indices compactly. It expands a row into owned cells on first access or when required for complex edits. The cost of expanding rows during frame extraction falls outside these timings. The results describe headless ingestion on this machine. Applications reading cells frequently should measure their own frame latency.

### With scrollback disabled

See the [16 KiB samples](results/2026-12-20-optimized-16384.json) and [64-byte samples](results/2026-12-20-optimized-64.json) for every input hash, executable hash, elapsed time, and retained row count.

| Workload | Ratty 16 KiB | Ghostty 16 KiB | Ratio | Ratty 64 B | Ghostty 64 B | Ratio |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Continuous ASCII | 4,576.3 | 2,179.2 | 2.10× | 2,258.4 | 1,485.3 | 1.52× |
| Log lines | 2,847.9 | 1,547.4 | 1.84× | 1,452.6 | 1,099.4 | 1.32× |
| CJK with color | 459.3 | 274.3 | 1.67× | 374.7 | 232.5 | 1.61× |
| Progress redraw | 784.9 | 384.2 | 2.04× | 659.3 | 335.6 | 1.96× |
| Short lines | 265.9 | 148.8 | 1.79× | 242.8 | 145.4 | 1.67× |
| RGB and bold | 445.8 | 249.1 | 1.79× | 353.1 | 233.2 | 1.51× |

### With a 1,000-row history budget

See the [16 KiB samples](results/2026-12-20-history-16384.json) and [64-byte samples](results/2026-12-20-history-64.json) for every input hash, executable hash, elapsed time, and retained row count.

| Workload | Ratty 16 KiB | Ghostty 16 KiB | Ratio | Ratty 64 B | Ghostty 64 B | Ratio |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Continuous ASCII | 3,509.6 | 888.8 | 3.95× | 1,974.0 | 632.9 | 3.12× |
| Log lines | 2,217.6 | 535.3 | 4.14× | 1,260.9 | 414.6 | 3.04× |
| CJK with color | 443.3 | 213.8 | 2.07× | 362.9 | 182.1 | 1.99× |
| Progress redraw | 788.2 | 385.9 | 2.04× | 657.8 | 341.1 | 1.93× |
| Short lines | 209.7 | 41.5 | 5.05× | 190.4 | 40.7 | 4.68× |
| RGB and bold | 417.4 | 188.2 | 2.22× | 337.5 | 176.6 | 1.91× |

## Private memory

[measure.py](measure.py) samples Linux `Private_Clean + Private_Dirty` from `/proc/PID/smaps_rollup` before constructing 32 panes and after feeding them. The table uses the median increase per pane across three fresh processes from the [16 KiB run](results/2026-12-20-optimized-16384.json). The memory test always uses a 1,000-line budget. The filled case sends each pane 600 deterministic varied lines of 80 ASCII characters plus CR/LF. Both retained 575 rows.

| Workload | Ratty KiB/pane | Ghostty KiB/pane |
| --- | ---: | ---: |
| Empty | 13.75 | 31.00 |
| Filled | 295.50 | 491.75 |

The filled run used about 40% less private memory per pane for Ratty. These counters include allocator behavior and runtime pages. Sampling happens before either probe extracts its frame. Expanding the entire history into owned cells can increase Ratty's memory use substantially.
