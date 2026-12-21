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

The test machine used an AMD Ryzen AI Max+ 395 on Linux x86-64. Both subprocesses inherited affinity to logical CPU 6. Each run used a fresh 96 × 26 terminal, zero scrollback, and about 4 MiB of complete repeated patterns. One warmup preceded seven measured samples per engine, alternating which engine ran first. Each sample times the feed loop and event collection. It excludes input transfer, terminal creation, frame extraction, and output serialization. The harness rejects a workload if its final state differs, history is nonzero, or results vary across samples.

Median throughput in MiB/s is shown below. The ratio uses unrounded values from the [16 KiB samples](results/2026-12-20-16384.json). The [64-byte samples](results/2026-12-20-64.json) show how call frequency affects the comparison. Both files include raw elapsed nanoseconds, input hashes, and executable hashes.

| Workload | Ratty 16 KiB | Ghostty 16 KiB | Ghostty / Ratty | Ratty 64 B | Ghostty 64 B |
| --- | ---: | ---: | ---: | ---: | ---: |
| Continuous ASCII | 60.3 | 2,156.2 | 35.74× | 60.7 | 1,495.9 |
| Log lines | 54.8 | 1,511.4 | 27.58× | 54.0 | 1,020.6 |
| CJK with color | 53.8 | 276.6 | 5.14× | 53.0 | 234.0 |
| Progress redraw | 58.7 | 379.3 | 6.46× | 57.7 | 335.1 |
| Short lines | 12.2 | 153.4 | 12.59× | 12.0 | 147.2 |
| RGB and bold | 69.9 | 242.6 | 3.47× | 68.5 | 229.2 |

These are local engine measurements. They do not predict key-to-screen latency, startup time, or application frame rate. Recheck on the same machine before attributing changes to a patch. Compare the same workload and chunk size, and keep the output checks in place.

## Private memory

[measure.py](measure.py) samples Linux `Private_Clean + Private_Dirty` from `/proc/PID/smaps_rollup` before constructing 32 panes and after feeding them, then divides the increase by 32. It uses a fixed 16 KiB chunk, a 1,000-line history budget, and the median of three fresh processes. The filled case sends each pane 600 deterministic varied lines of 80 ASCII characters plus CR/LF. Both retained 575 rows. No idle compression was requested.

| Workload | Ratty KiB/pane | Ghostty KiB/pane |
| --- | ---: | ---: |
| Empty | 238.5 | 31.1 |
| Filled | 4,163.3 | 493.6 |

The filled ratio is about 8.4× in the first run. The counters include allocator behavior and private pages touched by each runtime. They are incremental process measurements, not exact object sizes. Profile per-cell string allocation, blank-row construction, and scrolling before choosing an optimization. Those are candidates suggested by the implementation and the workload differences, not measured causes.
