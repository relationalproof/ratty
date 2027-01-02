# Comparing Ratty and libghostty-vt

Use the same preloaded input and compare the observable state before interpreting speed. The [shared driver](src/driver.rs) builds with both the [Rattle adapter](src/main.rs) and the [C adapter](ghost/adapter.c) with a [Rust wrapper](ghost/src/main.rs) for libghostty-vt 1.0.0. Batch throughput uses preloaded streams. The separate latency suite also sends real keystrokes to a Neovim PTY.

## Reproduce the comparison

Start in the Ratty root after the [quick start](../README.md#quick-start) on x86-64 Linux. Install xz, tmux, less, fzf, and libpng development files. Use rustup to install Rust 1.99.1. No private repositories, package registries, or host Neovim installation are required for the reference probe. The [build script](../tools/compat.sh) verifies the SHA-256 digest of each download before unpacking it. The build uses the official [libghostty-vt 1.0.0 source](https://release.files.ghostty.org/libghostty-vt/1.0.0/libghostty-vt-1.0.0.tar.gz) and [dependency bundle](https://release.files.ghostty.org/libghostty-vt/1.0.0/libghostty-vt-1.0.0-deps.tar.gz), Zig 0.17.1, Neovim 0.12.6, and libsixel 1.10.5. Remove the generated `build/public` directory to repeat the download and build from scratch.

```sh
export RUSTUP_TOOLCHAIN=1.99.1
./bench/build.sh
python3 -B bench/test_bench.py
python3 -B bench/test_migration.py
./abi/check.sh
python3 -B bench/test_substitution.py
python3 -B bench/inventory.py
python3 -B bench/behavior.py
python3 -B bench/test_annotations.py
python3 -B bench/test_oracles.py
python3 -B bench/test_graphics.py
python3 -B bench/test_sixel.py
python3 -B bench/test_pty.py
python3 -B bench/input_check.py --json build/input.json
python3 -B bench/test_tui.py
python3 -B bench/verify.py --editor --json build/comparison.json
python3 -B bench/resize_bench.py --runs 31 --cpu 4 --json build/resize.json
python3 -B bench/measure.py --runs 21 --cpu 4 --json build/large.json
python3 -B bench/measure.py --runs 21 --cpu 4 --chunk 64 --json build/small.json
python3 -B bench/measure.py --runs 21 --cpu 4 --history 1000 --json build/history-large.json
python3 -B bench/measure.py --runs 21 --cpu 4 --history 1000 --chunk 64 --json build/history-small.json
```

To reproduce the separate [WebAssembly input comparison](ghost/wasm.mjs), install Node.js 22 or newer and run the following commands after `./bench/build.sh` with the same Rust toolchain. The script builds the reference from the verified offline bundle with the baseline Wasm target and SIMD disabled. It uses a separate install directory to preserve the native libraries. The [inventory](inventory.py) counts direct references across both targets and checks native logging. Run the Wasm test to exercise the Wasm calls.

```sh
rustup target add wasm32-unknown-unknown
./bench/wasm.sh
```

Omit `--cpu 4` to use the first CPU allowed by the current process. Ratty uses Rattle 5584ef617 with whole-program O3 and fallback disabled. Ghostty uses Zig ReleaseFast, SIMD enabled, and the baseline x86-64 Linux GNU CPU target. Both probes use the same Rust driver. The C adapter sets the same host profile as Ratty, including mode 2027, VT220 attributes with ANSI color and firmware 10, and pixel size reports after the first resize. It reads the viewport through the render state, the rightmost column directly from the grid to catch stale cached spacers, and history through grid references.

## Feature traces

[behavior.py](behavior.py) maps named examples to the [feature matrix](../COMPATIBILITY.md). Each example starts two fresh probes with a 128-row history budget. It compares every output frame, including ordered events and retained history, and each requested input encoding, annotation, selection, search result, restored state, or image. The session persistence examples resume the two engines from their respective snapshot formats. Each trace runs with feed chunk sizes 1, 7, and 16,384 bytes. The alternate scroll cases compare mode reports. Wheel translation belongs to the host.

The 16,384 traces include all nine mouse buttons under five encodings, drag boundaries, directional selections across hard and soft breaks, image placement at the right edge, retained history across size changes, and mode queries before and after restoration. Additional traces compare ANSI palette redraws, keypad and modifier keys under six negotiation settings, and height changes around 16 and 64 rows. Split commands resume in eight screen contexts. Additional cases vary the source rectangle of an image, switch screens with saved modes, pop nested keyboard flags, search across wraps, and split control strings at eight offsets. Other traces cover shared image anchors, wide-cell selections, resize reports, hidden keyboard stacks, saved modes, underline and palette reports, and pointer format changes. Another 1,024 cases vary short and empty lines, height changes across restoration, interrupted SGR commands, paste and focus modes, Kitty key releases, clipped pointer drags, line edits with explicit zero counts, and shared image anchors across resizes. Other traces cover cursor and edit parameter counts, interrupted visibility changes, edge releases, alternate screen height changes, history searches, Kitty keyboard restoration, and hyperlink erasure.

The v0.38.0 additions include 256 each for border drags, fixed footer edits, and character edits across row cache boundaries. The driver also checks those 768 traces with an intervening snapshot. Another 256 vary image metrics and 256 combine Kitty keyboard pushes, flag edits, and pops.

The v0.39.0 additions cover width changes followed by height adjustments, scrolling before a one-row shrink, and cursor edits that replace styled text. Each group includes 256 direct traces and 256 with an intervening snapshot. The remaining 512 traces vary image cell metrics during a height change and exercise key repeats and releases across pushes and pops.

The next 2,048 cases cover changes in the number of wraps on a long line, combining characters and emoji near the right margin, text selection across a width change, and height changes after the hidden primary grid reflows. Each case runs both directly and with a snapshot. The driver uses the reference grid for legacy DEC 2027 traces so an unchanged render row cannot hide a combining mark.

The latest 2,048 traces exercise narrowing and widening in succession, switching DEC 2027 within a cluster, clearing scrollback after a height cycle, and resizing after origin and wrap changes. Every live sequence in this group has a second run with a snapshot before its final operations. Across the full matrix, the driver reruns all 5,847 persistence traces with the optional Ghostty restore rule. Each trace has a unique name and request sequence.

Other groups cover standalone colors, destructive backspace, cursor visibility, pointer movement, alternate screens, prompt markers, tab stops, and saved cursors clipped by a resize.

```sh
python3 -B bench/behavior.py --case resume-hidden-reflow-1049-5-3--1-1
python3 -B bench/behavior.py --case cluster-edge-5-0-l-0
python3 -B bench/behavior.py --case resume-drag-4-3-1-1-1-65
python3 -B bench/behavior.py --case repeat-after-motion
python3 -B bench/behavior.py --case restore-saved-wrap-policy
python3 -B bench/behavior.py --case restore-saved-wrap-policy --ghostty-wrap
python3 -B bench/behavior.py --case hidden-1049
python3 -B bench/behavior.py --case kitty-before-metrics
python3 -B bench/behavior.py --json build/behavior.json
diff -u bench/behavior.json build/behavior.json
```

The JSON records the number of steps before repeating the trace at different chunk sizes. Each digest covers both outputs at every step in chunk order, Ratty first, each prefixed with its byte length as a little-endian u32. Image observations use JSON with width, height, RGBA hex, and sorted placement records. The driver rejects duplicate names and identical step sequences. The driver runs each persistence trace twice with the same inputs. Only Ratty receives a different restore option. The reference always uses its own restore. The top-level totals use the default reader. The optional results reuse the traces without a restore. Their separate persistence digests and additional comparison count appear under `ghostty_restore`.

The default reader must differ at steps 5 and 6 of `restore-tab-wrap` and step 4 of both `restore-saved-wrap-policy` and `restore-retained-wrap-policy`. [Uninterrupted controls](test_migration.py) check all three. The optional policy must match every step. The earlier `restore-tab-wrap-ghostty` command remains an alias for `--case restore-tab-wrap --ghostty-wrap`. All REP cases must agree, including cursor movement, erasure, and migration. A change in either direction requires review. If both outputs change together, the digest check still fails until reviewed. A changed feature row or trace count also requires updating the matrix. Inspect the differing step and rerun the affected trace before replacing a baseline.

## Focused performance checks

Build the native probes in both checkouts. From the new checkout, run the following with an available logical CPU.

```sh
python3 -B bench/paired.py ../ratty-v0.19.0/bazel-bin/bench/ratty_probe --focus --pairs 60 --cpu 4 --json build/focus.json
```

Each pair alternates which release starts first. It compares two sets of 93 individual height changes at 96 columns. One starts with 575 history rows and the other with a header above blank rows. The driver then renders 61 static frames per engine after warm-up. Every height change must produce the same frame. Each incremental image must have zero damage and match a full repaint. The driver also checks image hashes across releases. The JSON includes raw resize timings, static incremental P50 and P95 per trial, binary digests, and the median of paired time ratios expressed as a percentage change. The `height_transitions` and `blank_transitions` arrays separate the 26-to-16, 16-to-40, and 40-to-26 row steps. Each step reports median P50 and nearest-rank P95 times over the trials. The percentage change and its lower and upper quartiles summarize the paired ratios for each percentile. Positive values indicate a slowdown. Repeat on an idle machine before interpreting sub-microsecond differences.

### Height changes on both screens

[resize_pools.py](resize_pools.py) runs 31 measured cycles per pair after one warm-up cycle. It compares every frame, including the primary screen after leaving the alternate screen. The `populated` case uses the numbered 69-byte lines from the CPU gate to distinguish long rows from short `scrollback` lines. Each result identifies the input by SHA-256. The fifth case, `saved`, saves a cursor on row four before shrinking from 26 to 16 rows. After the final resize it restores the cursor and checks the position report outside the timed samples. Pass `--single-row` to cycle through heights 25, 26, 27, and 26. The report separates the two returns to 26 by their starting height. Run all six cases against libghostty-vt and v0.40.0. For v0.21.0, select the three cases with equivalent output. That release loses a history row in the hidden-primary case, so the full comparison stops with an error.

```sh
python3 -B bench/resize_pools.py --pairs 30 --cpu 4
python3 -B bench/resize_pools.py --single-row --pairs 30 --cpu 4 --json build/single-row.json
python3 -B bench/resize_pools.py --pairs 30 --cpu 4 --previous ../ratty-v0.40.0/bazel-bin/bench/ratty_probe \
    --json build/pools-previous.json
```

The JSON records raw samples in nanoseconds, per-transition percentiles and the median paired percentage change. Negative values mean Ratty took less time. The primary and alternate cases disable history. The scrollback, saved, and hidden-primary cases set a 1,000-row budget. Each screen without scrollback can retain up to 64 cleared rows totaling at most 16,384 compact cells. Width changes discard those rows. The cache is absent from snapshots.

The strict job also runs [a counting allocator](allocations.rs) against the portable Rust build. For each case, three warm-up cycles precede 300 height changes. The job requires zero allocation calls during the measured loop and identical snapshots before and after. This check excludes startup, width changes, and snapshot creation.

Every compatibility job also runs a [paired release gate](../TESTING.md#snapshot-validation) against v0.40.0. It checks final snapshot equality and repeats any workload with sustained P50 or P95 regressions. The [portable driver](release_probe.rs) uses optimized Rust libraries. A separate [native gate](../TESTING.md#native-release-gate) compares 46 metrics across native input, full and incremental image painting, height changes, and live Neovim. A separate [cross-CPU check](../TESTING.md#cross-cpu-performance) tracks 14 short-line and height metrics per logical CPU. The compatibility artifact includes `release-gate.json`, `native-gate.json`, `cpu-gate.json`, and [`cpu-trend.json`](../TESTING.md#cpu-trends-across-releases). The trend report retains eight previous releases and computes cumulative changes only when all adjacent measurements agree on CPU model, shared probe, and output.

### Progress line redraws

Use `python3 -B bench/paired.py ../ratty-previous/bazel-bin/bench/ratty_probe --redraw --pairs 30 --cpu 4 --json build/redraw.json` with an available logical CPU. Each probe receives about 4 MiB of carriage returns, whole-line erasures, and plain, indexed, RGB, or wide text. The 16 cases combine those patterns with 64-byte or 16 KiB writes and zero or 1,000 history rows. Each pair reverses the starting build. Every final frame must agree across builds and trials. Positive percentage changes mean the current build took longer.

## Compatibility in v0.40.0

[Width and animation checks](test_oracles.py) compare all 1,112,064 standalone scalar widths, 6,812 property and selector frames, 4,596 on-screen segmentation cases, 1,308 checkpoint splits, and 144 DEC 2027 transitions. The animation test varies playback state, loop count, frame duration, and control messages across 192 scenarios, restoring a snapshot before each control change. At 5,592 checkpoints it compares both the image and the remaining time until the next update. Another 144 schedules exercise two animations with different deadlines, including frame insertion and deletion during playback. They add 2,016 checkpoints for both images and their shared timer. Both tests use a simulated clock so the results are independent of host speed.

[Automatic placement checks](test_oracles.py) run 17 sequences with three chunk sizes. After each of 222 operations the Ratty probe restores its state and compares three image IDs with a continuously running reference. The cases cover explicit and automatic placements with the same number, erasure, retransmission, screen switches, relative parents, and virtual placements.

[Split terminator tests](test_oracles.py) check six direct commands both before and after the final backslash. Another 12 streams use [shared migration cases](../tests/placement_cases.py) with four checkpoints each. They compare a relative placement before and after a resize, during a partial replacement or deletion, and after completing the command. The native and hybrid exchange uses the same streams.

[Independent helpers](test_oracles.py) compare window titles, palette and RGB attributes, mode and size reports, and hard reset with the reference API. They also compare visible placements with three image layers, override cursor key mode for individual encoders, and check output selection and endpoint adjustment. Twelve screen switch cases vary the primary and alternate pending wrap flags independently for modes 47, 1047, and 1049.

The interactive probe consumes row damage during frame extraction. It caches at most 128 viewport rows and 8,192 cells, skipping payloads above 24 bytes per column on average. It always emits the current wrap flag. A resize invalidates rows through the terminal's damage report, and a restore discards the cache. History is serialized independently. The tests compare every emitted frame against the reference, including updates to expanded graphemes. The `blank` resize workload varies the height of a mostly empty screen. The original `height` workload continues to transfer rows between a populated history and the viewport. It starts with 575 history rows. The `full` workload refills the terminal to exactly 1,000 history rows before every timed shrink from 26 to 16 viewport rows. This forces a 478-row eviction. The reported time excludes refill and comparison. The [capacity test](test_bench.py) also grows and restores the viewport and verifies the entire history after each step.

Run `python3 -B bench/test_oracles.py` for the [reference checks](../COMPATIBILITY.md#independent-parser-and-report-checks), including animation timing, color scheme changes, and write boundaries.

The live benchmark waits for a quiet interval after Neovim shows the cursor. It establishes a byte-for-byte startup reference from two matching launches in at most three attempts per process. Each trial can launch up to three editors to obtain those exact bytes before timing begins. If startup input varies, the driver logs both SHA-256 digests and replays both streams on both probes. Any difference in terminal frames, events, or pixels fails the run. Failure to reproduce the startup bytes also stops the run. The driver never retries a key update or replaces any timed sample.

Both engines use the same decoder and renderer. The grouped decoder checks four viewport rows at a time, including their wrap flags. After a miss it checks individual rows and blocks of six cells. After the first changed block it tests the entire remaining suffix once. Comparisons start at the current byte offset so changes in the length of earlier glyphs cannot shift a cache hit. The [offscreen renderer](raster.py) reads those rows directly and restores the changed span of each row and the glyph underneath the previous cursor, then draws the opaque cursor at its new position. A cursor-only jump leaves the intervening text untouched. The renderer caches at most 95 opaque tiles per canvas for printable ASCII with default colors and no styling. Styled, wide, and combined glyphs still use the general layout path. Both probes use grayscale font antialiasing on the offscreen surface to keep glyph coverage stable at span boundaries. [Frame tests](test_latency.py) compare incremental updates with fresh canvases and require both engines to produce identical pixels during a live Neovim session. The [release comparison](version_pair.py) runs both probes with the current renderer by default. For end-to-end measurements with each version's own decoder and renderer, add `--previous-decoder ../ratty-v0.40.0/bench/probes.py --previous-renderer ../ratty-v0.40.0/bench/raster.py`. Use only a trusted checkout because the harness executes both files. The report records the hashes of both decoders and both renderers. The `decode` sample measures the Python frame decoder after receiving the full reply. It is included in `total` and excludes the native probe's `extract` interval. The comparison rejects any mismatched input, terminal frame, or pixel digest.

Run `python3 -B bench/test_annotations.py` after building both probes. The suite compares word ranges with timed double clicks and line ranges with triple clicks. It follows selection endpoints into history and across reflow, checks plain and styled rows, and verifies motion coalescing before and after an explicit reset. The reference adapter requires the buffered, allocated, and streamed selection bytes to agree. [The inventory](../COMPATIBILITY.md) counts the distinct public reference functions used by the adapter independently of the number of matching cases.

Run `./check.sh --reference --strict --fuzz` to reproduce the [CI workflow](../.github/workflows/compatibility.yml). The [generator](../TESTING.md#deterministic-differential-fuzzing) exercises 8,192 VT sessions and 1,024 interactive sessions per push. The baseline contains 36 new public cases in place of the former private fixtures.

[verify.py](verify.py) replays each input with 1-byte, 7-byte, and 16 KiB writes on each engine. A change caused by splitting the same stream fails immediately. Across engines it compares the full cursor position even when hidden, visibility, pending wrap, active screen, history length, soft wraps, grapheme bytes, cell widths, foreground, background, underline color and type, and individual style flags. It compares ordered bell, title, working directory, progress, synchronized output, OSC 7501 status, and PTY reply events including the reply bytes. The Ratty adapter plays the host role for capability queries. It encodes one response with default capabilities and the original terminator.

Run `./check.sh --coverage --reference --strict` to include both reference checks, the optimized probe tests, live negotiation, and a fresh Neovim recording. The [strict report](compatibility.json) records 3,371/3,371 matches. Verification rejects missing groups, changed case counts, and **any** discrepancy. Standalone verification without `--editor` checks the 3,368 non-editor cases.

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
| Horizontal margins, origin, editing, and wrapping | 208/208 |
| Column modes and reverse-video reports | 6/6 |
| Resizes, cursor restoration, and reflow | 169/169 |
| Unicode resize round trips with history | 300/300 |
| Same Unicode inputs without history | 300/300 |
| History pages at widths 1 through 257, 320, 384, and 512 | 260/260 |
| Resize with populated history | 20/20 |
| Scrollback eviction boundaries | 5/5 |
| Directory, progress, and synchronized output | 3/3 |
| Neovim 0.12.6 open, edit, and scroll | 3/3 |

[The capture](nvim_capture.py) starts Neovim with a temporary home and a generated buffer. It replays cumulative output at three checkpoints. Each checkpoint includes the same startup queries. Both engines returned 16 replies totaling 293 bytes in this recording. The recording leaves replies unsent so both probes see identical input.

The probes distinguish a printed space from an untouched blank. They compare every retained history cell and wrap flag in chronological order, using grid references on the Ghostty side. [Separate comparisons](test_annotations.py) check OSC 52 requests with a synthetic clipboard, OSC 8 URIs, OSC 133 cell roles and cursor state, formatted selections, logical line and select-all endpoints, and search ranges. The incremental search comparison walks both directions past wraparound and checks each selected index and pair of screen coordinates. The probes omit raw prompt event payloads. [The inventory](inventory.json) records the public functions by header and the mode reports from both engines. These results cover the listed streams. Unicode segmentation has a [separate conformance suite](../TESTING.md#unicode-conformance). The display tests cover the boundary between Prepend and Latin-1, including a split across writes.

### Resize and reflow

Run `python3 -B bench/geometry.py` to isolate [the geometry checks](geometry.py). They compare the entire frame and event trace after each fragment and each resize. For the two large scrollback groups the driver splits the input inside each probe and extracts one frame per operation. This avoids serializing thousands of full history frames per case. Each probe starts at 96 × 26. The frame protocol reserves a length of 0xffffffff for four little-endian u16 values giving columns, rows, cell width, and cell height. Two-element tuples default to 10 × 21 pixels per cell. Cursor coordinates use little-endian u16 fields. The Python driver caps requested grid and history dimensions at one million cells and rejects encoded frames larger than 32 MiB. The harness tests both cursor coordinates beyond 255 on a 320 × 260 grid.

For the 208 horizontal margin cases and six column mode cases, the Ratty driver saves, restores, and checks the entire versioned image at each checkpoint. The reference driver continues uninterrupted. The 80/132-column tests use cursor and size reports to sample the wider grid before returning to 80 columns for the frame comparison.

The 169 geometry cases include 69 scripted sequences and 100 seeded round trips. They cover hard breaks, pending wrap, printed spaces, alternate-screen clipping, margins, partial parser input, saved cursors, style, one-column grids, and synchronized output. Another 300 seeded sequences mix wide glyphs, emoji, combining marks, and spaces. Each runs with 1,000 history rows and again with none. This catches a first visible row that continues a line whose beginning was discarded.

### Host input

[The input driver](input_check.py) compares [138,120 encoded events](input_counts.json) independently of the fixed frame cases. In an interactive session with `host_input=True`, the driver sets the high bit of the message length for an input request. The payload contains 1 to 4,096 bytes. Each probe returns two zeroed 64-bit timing fields, a little-endian 32-bit length, and the encoded bytes. The [matrix](../COMPATIBILITY.md) lists the covered modes and host responsibilities.

### Graphics and clipboard transactions

The [graphics comparison](test_graphics.py) sends 118 fixed and 64 seeded sessions. Both probes expose an image by ID with its dimensions, straight-alpha RGBA8 pixels, and sorted placement records. The reference adapter registers a libpng callback. Ratty decodes PNG through its own filters and Rattle zlib. Every step includes both the terminal frame and a Ratty checkpoint round trip. The [independent CPU compositor](pixels.py) uses libghostty-vt RGBA and geometry to check each pixel of both Ratty renderers. [Sixel fixtures](test_sixel.py) compare with libsixel 1.10.5. Text benchmarks keep image storage disabled.

The [annotation suite](test_annotations.py) also compares 60 OSC 5522 transactions using synthetic host data. See [the verification guide](../TESTING.md#graphics-and-clipboard-comparisons) for reproduction details.

### Bidirectional PTY negotiation

[The host](negotiation.py) sends only validated PTY reply records back to a local master. It queues partial writes, updates the kernel window size, and collects output until the pending writes drain and the PTY goes quiet. The default checkpoint allows five seconds and 1 MiB of combined input, output, and replies. The host restores the master's original blocking mode on exit.

[Five tests](test_pty.py) run separately from the 3,371 cases. The raw slave verifies the bytes it receives, including mode 2048 resize reports, device and cursor status, keyboard flags, OSC 7501, and DCS queries. The editor test runs twice. Each engine owns the PTY once while a second probe receives identical blocks and resize calls. The test compares every frame and event trace before forwarding a single copy of each reply. It checks actual edits and redraws, ordered events, replies, and final cells after startup, editing, scrolling, shrinking to 78 × 20, and growing to 103 × 32. Neovim's follow-up `Ms` query tests terminfo reporting without accessing a clipboard.

[Eight TUI tests](test_tui.py) also drive Bash Readline, fzf, Neovim, less, and less inside tmux with the negotiated input encoders. The pager tests check visible file contents before and after navigation. Three tests mirror a live PTY to both probes and compare every intermediate output frame and input encoding. Neovim navigates a 300-line buffer, pastes a numbered label with a wide character, undoes each change, and resizes every fourth cycle. The less session reverses direction after every 32 lines. Bash pastes and runs a command, checks its numbered output, and waits for the next prompt. The strict suite uses four cycles per application. Reproduce the longer nightly test with the command below.

```sh
RATTY_TUI_CYCLES=512 python3 -B bench/test_tui.py -fv TestTui.test_editor_cycles TestTui.test_pager_cycles TestTui.test_shell_cycles
```

### Matching scrollback eviction

The reference removes complete pages. The Ratty probe uses `Terminal::with_ghostty_history` to model standard libghostty-vt 1.0.0 pages on x86-64 Linux. The [budget calculation](../vt/src/history.rs) fits the largest number of rows whose headers and cells occupy at most 46,450 eight-byte units. The header region rounds up to a multiple of 16 units. Resizing recomputes the page size from the original line budget. A nonzero budget holds at least one page.

At 96 columns, adding the 1,001st scrollback row removes 478 rows and leaves 523. Five numbered streams check the actual retained cells before and after two evictions. The width sweep crosses a page boundary at each sampled width with a one-line budget. Twenty additional sequences resize populated history at a 1,000-line budget and keep scrolling after resizing back. Other builds, unsampled widths, and pages split by resource pressure require separate validation. The default `Terminal::new` keeps an exact line limit.

## Performance in v0.10.0

[Three sets](results/v0.10.0/) on logical CPU 4 of an AMD Ryzen AI Max+ 395 include 21 ingestion trials per workload, 31 resize trials, six interactive trials and 31 image trials. The median Ratty-to-libghostty-vt ingestion ratio for each of 24 workloads ranged from **1.44× to 5.02×**. Other builds were active on the host. These results describe the measured conditions and have substantial scheduling noise.

The [first](results/v0.10.0/run-1/regression.json), [second](results/v0.10.0/run-2/regression.json) and [third](results/v0.10.0/run-3/regression.json) comparisons against the historical v0.9.0 Ryzen run flagged zero, four and one ingestion ratios respectively. In the third set all sixteen graphics timing metrics crossed the 20% threshold. Taking medians across sets still flagged full and incremental P95 for static and overlapping images. Log and CJK total frame P50 also exceeded Ghostty's on this host. We retain all samples.

| Operation, median of three run statistics | Ratty (µs) | libghostty-vt (µs) |
| --- | ---: | ---: |
| Wrapped resize | 31.56 | 110.88 |
| Cluster resize | 162.57 | 249.82 |
| Neovim total P50 | 327.78 | 357.91 |
| Neovim total P95 | 1215.94 | 2083.65 |
| Log total P50 | 2684.53 | 2447.97 |
| Log total P95 | 3120.74 | 3183.95 |
| CJK total P50 | 2005.32 | 1336.42 |

### ABI cell reads

The [Linux harness](cell_reads.c) writes a styled log line and reads the entire 128-column bottom row, including a wide pair. It warms up a 32-row viewport with a 1,000-row history and times 8,192 feed-and-read cycles. Both versions must produce the same cell checksum. Private memory growth includes the initial history fill. For each metric the table uses the median of [11 alternating trials](results/v0.10.0/cell-reads.json) per version. The new accessor reads one scalar or borrows the existing grapheme, avoiding a full row expansion during rendering.

| Metric | v0.9.0 | v0.10.0 |
| --- | ---: | ---: |
| Per-row P50 | 5.069 µs | 1.533 µs |
| Per-row P95 | 5.931 µs | 1.754 µs |
| Private growth | 13,288 KiB | 920 KiB |

Use the same toolchains to build both checkouts. Each needs `./abi/check.sh` and `./bench/build.sh`. Run the following commands from the current checkout. The [paired driver](paired.py) alternates which engine runs first and checks matching output before reporting the median of adjacent elapsed-time ratios. Positive changes indicate higher elapsed time.

```sh
python3 -B bench/cell_reads.py --cpu 4 --previous ../ratty-v0.9.0/build/abi --runs 11
python3 -B bench/paired.py ../ratty-v0.9.0/bazel-bin/bench/ratty_probe --cpu 4
```

The [direct comparison](results/v0.10.0/paired.json) used ten pairs for each of the 24 ingestion workloads and four graphics scenes. All final frame hashes, image hashes, damage counts, and usage records agreed. Ingestion time changes ranged from −5.0% to +3.0%. Full rendering P95 for overlapping images increased 14.1%. Incremental rendering P95 for the same scene decreased 10.0%. No paired increase exceeded 20%.

## Performance in v0.9.0

The [first](results/v0.9.0/run-1/), [second](results/v0.9.0/run-2/), and [third](results/v0.9.0/run-3/) runs used logical CPU 4 on an AMD Ryzen AI Max+ 395. Each set includes 21 ingestion trials, 31 resize trials, six interactive trials, and 31 CPU image trials. All three used the same pair of optimized native executables. These measurements exclude the language bindings and GPU uploads.

Taking the median of the three paired Ratty-to-libghostty-vt throughput ratios per workload gives **1.40× to 4.83×** across 24 combinations. No ingestion trial set raised a review flag against the [v0.8.0 baseline](results/v0.8.0/run-1/). The second set flagged static image P95 for full and incremental rendering. Neither flag repeated in the other two sets. The raw [image report](results/v0.9.0/run-2/graphics-regression.json) retains both observations.

The table gives the median of three run-level statistics in microseconds. The interactive measurements include the common offscreen renderer. The log workload has a slightly higher total P95 in Ratty.

| Operation | Ratty | libghostty-vt 1.0.0 |
| --- | ---: | ---: |
| Height resize, median | 0.230 | 0.291 |
| Wrapped resize, median | 13.555 | 60.764 |
| Cluster resize, median | 34.014 | 164.409 |
| Neovim total P50 | 147.48 | 192.84 |
| Neovim total P95 | 187.95 | 225.07 |
| Log total P95 | 1783.45 | 1773.33 |

## Performance in v0.8.0

The [first](results/v0.8.0/run-1/), [second](results/v0.8.0/run-2/), and [third](results/v0.8.0/run-3/) trials used the same two probe binaries on logical CPU 4 of an AMD Ryzen AI Max+ 395. Each trial includes 21 ingestion samples per workload, 31 resize cycles, six frame runs per engine, and 31 samples per image scene. All comparisons check identical output. See the reproduction commands above and the [frame requirements](#interactive-and-frame-latency).

Across the 24 workloads, the median of the three paired throughput ratios ranged from **1.51× to 4.77×** relative to libghostty-vt 1.0.0. No trial raised an ingestion flag against v0.7.0. The second trial raised seven image timing flags. The first and third raised none. All three trials remain in the summaries. CPU pinning does not isolate scheduling or clock changes.

The table shows microseconds. Each new entry is the median of three run-level statistics. Resize uses the median of 93 operations within each run. Frame latency uses the P95 of the complete update, including transport, decoding and painting. The historical column is the single recorded v0.7.0 run. A difference from that column can include changes in system load.

| Workload | Ratty v0.7.0 historical | Ratty v0.8.0 | libghostty-vt 1.0.0 |
| --- | ---: | ---: | ---: |
| Height only | 0.461 | 0.220 | 0.271 |
| 600 hard lines | 15.279 | 7.124 | 70.693 |
| 48,000 continuous ASCII bytes | 14.958 | 12.714 | 57.387 |
| Colored CJK | 9.959 | 5.250 | 61.575 |
| Emoji and combining marks | 37.370 | 36.359 | 167.064 |
| Alternate over primary history | 14.317 | 7.163 | 69.029 |
| Progress redraw P95 | 198.583 | 197.641 | 274.596 |
| Log scroll P95 | 1772.276 | 1703.910 | 1805.369 |
| CJK scroll P95 | 1115.564 | 1079.176 | 1183.973 |
| Neovim P95 | 247.043 | 183.044 | 270.248 |

Ratty's median full and incremental image times were 184.02 and 20.24 µs for movement, and 885.94 and 51.77 µs for overlap. All three trials measured a 4,556 KiB private memory increase with 4 MiB of decoded images. The [graphics comparison](#image-compositor-and-memory) checks the same scenes and pixel hashes as v0.7.0.

### Live release comparison

Use a native probe from the previous checkout as the baseline. The following example rotates through three logical CPUs. Adjust the CPU list for the host.

```sh
for cpu in 11 1 10; do
    python3 -B bench/version_pair.py ../ratty-v0.40.0/bazel-bin/bench/ratty_probe \
        --pairs 10 --cpu "$cpu" --json "build/live-$cpu.json"
done
```

The default is four pairs. Choose a positive even count to balance the starting order. Every pair compares all 93 height changes and runs six live Neovim sessions per build. The test verifies matching input, frame, and pixel digests across trials. The `summary_us` values are median trial statistics. For `change_pct`, the driver first divides the current time by the previous time in each pair, then converts the median ratio to a percentage change. Positive values indicate longer times. Height uses median latency. Feed, frame extraction, painting, and total time use P95. Total time includes Neovim and host scheduling and ends after offscreen painting.

### Separate the decoder from the probe

By default, both probes run through the current decoder. Repeat the comparison with a trusted copy of the previous decoder to include host decoding changes. The optional flag executes Python code. Inspect the source before using it. The report records both decoder hashes. Both runs check the same input, frame, and pixel signatures.

```sh
git show v0.24.0:bench/probes.py > build/previous-probes.py
python3 -B bench/version_pair.py ../ratty-v0.24.0/bazel-bin/bench/ratty_probe --pairs 10 --json build/common.json
python3 -B bench/version_pair.py ../ratty-v0.24.0/bazel-bin/bench/ratty_probe --pairs 10 --previous-decoder build/previous-probes.py --json build/host.json
```

### Direct release comparison

Measure the two Ratty builds on the same core to reduce the effect of comparing different days. Build the v0.7.0 probe in a sibling checkout with its pinned dependencies. From the v0.8.0 checkout, after building the probes and installing the frame dependencies, run the following command.

```sh
python3 -B bench/version_pair.py ../ratty-v0.7.0/bazel-bin/bench/ratty_probe --cpu 4
```

[The harness](version_pair.py) alternates which release starts each of four trials. Each trial includes 93 height changes and six live Neovim runs per version. It checks the raw frames and the Neovim input and pixel signatures before accepting timings. The [raw results](results/v0.8.0/version-pair.json) identify the two builds by the same SHA-256 values recorded in the release benchmarks. Median trial statistics follow in microseconds.

| Metric | v0.7.0 | v0.8.0 |
| --- | ---: | ---: |
| Height-only resize median | 0.226 | 0.200 |
| Neovim frame extraction P95 | 16.486 | 12.769 |
| Neovim end-to-end P95 | 197.150 | 192.397 |

Partial erases can now stay compact. The probe batches repeated cells and identical empty rows within a frame. Extraction includes this serialization work. Total latency includes PTY scheduling and the shared renderer. Extraction P95 fell in all four trials. End-to-end P95 rose in three of the four pairs, with a median paired increase of 1.197 µs. The separate column medians do not establish an end-to-end improvement.

## Image compositor and memory

The detailed image, resize, interactive, and ingestion tables below are the v0.7.0 baselines. See [v0.8.0](#performance-in-v080) for the new measurements.

The [graphics harness](graphics_bench.py) measures Ratty's full and incremental CPU paths on the same terminal state. Both reuse their output allocations. The timer includes layout, clearing, and blending. It excludes packet decoding, serialization, host uploads, and presentation. The harness alternates paint order and compares every byte after each pair. [Raw samples](results/v0.7.0/graphics-bench.json) cover one warmup and 31 measured pairs per workload on logical CPU 4 of an AMD Ryzen AI Max+ 395.

| 480 × 256 scene | Full P50 / P95 (µs) | Incremental P50 / P95 (µs) | Median repainted pixels |
| --- | ---: | ---: | ---: |
| Unchanged | 183.11 / 192.86 | 0.69 / 1.03 | 0 |
| Moving image | 184.20 / 189.31 | 20.43 / 21.39 | 5,760 |
| Moving beneath a translucent layer | 885.12 / 953.35 | 52.07 / 55.46 | 5,760 |
| Full background replacement | 184.29 / 190.33 | 178.85 / 187.11 | 122,880 |

Moving the 64 × 32 foreground repainted a median 4.69% of the surface. Replacing the entire background still requires a complete repaint. Timings compare two Ratty APIs. The reference library supplies placement and image data for correctness checks.

Three fresh probes each retained 256 images at 64 × 64 RGBA8. The exact frame budget rose to 4 MiB and returned to zero after deletion. Median private memory increased by 4,556 KiB. Allocators can retain freed pages. The JSON includes Linux private memory before loading, at peak retained image count, and after deletion.

```sh
python3 -B bench/graphics_bench.py --cpu 4
python3 -B bench/graphics_regression.py build/graphics-bench.json
```

Strict CI checks image hashes, damage areas, scene definitions, and logical usage on every CPU. [Graphics regression checks](graphics_regression.py) compare P50, P95, and the private memory increase when CPU models match. Increases above 20% trigger advisory review. Pass `--fail` on a controlled runner to enforce the threshold. The v0.7.0 samples establish the first graphics baseline.

## Resize latency in v0.7.0

[resize_bench.py](resize_bench.py) runs persistent probes pinned to logical CPU 4 on an AMD Ryzen AI Max+ 395. Each starts at 96 × 26 with a 1,000-line budget. The height cycle uses 16, 40, then 26 rows. All other cycles use 80, 120, then 96 columns. One warmup cycle precedes 31 measured cycles. The harness alternates engine order at every resize and compares complete frames, including history, outside the timer.

The table shows median microseconds per resize over 93 samples per engine. Timing includes resizing and draining events. It excludes IPC, frame extraction, and painting. The ratio divides Ghostty time by Ratty time. See the [paired results](results/v0.7.0/resize.json) for release v0.7.0. Timing varied across runs, particularly for height changes. Small differences in height-only medians can change sign between runs.

| Workload | Ratty µs | Ghostty µs | Ratio |
| --- | ---: | ---: | ---: |
| Height only | 0.461 | 0.291 | 0.63× |
| 600 hard lines | 15.279 | 71.845 | 4.70× |
| 48,000 continuous ASCII bytes | 14.958 | 60.503 | 4.04× |
| Colored CJK | 9.959 | 60.533 | 6.08× |
| Emoji and combining marks | 37.370 | 168.856 | 4.52× |
| Alternate screen over primary history | 14.317 | 66.746 | 4.66× |

Ratty took longer for height-only changes in this run. Height changes move rows across the viewport boundary. Intact hard lines keep their storage. Wrapped runs copy compact codes when the palettes agree and both halves of every wide character fit. The fallback handles split pairs, padding, and expanded graphemes.

## Interactive and frame latency

The remaining measurements use the same v0.7.0 probe binaries. The latency workload keeps the original one-way replay protocol. Live negotiation has its own correctness tests.

Use Linux with Fontconfig, Pycairo, PyGObject, Pango, and the PangoCairo introspection bindings. The tests run without a display server.

```sh
./check.sh --coverage --reference --frames
python3 -B bench/latency.py --cpu 4 --runs 6 --json build/latency.json
```

The [latency harness](latency.py) starts a separate persistent probe for each engine and alternates which engine runs first. Both probes keep state between updates. Each frame contains the complete 96 × 26 viewport and events for one write, with scrollback disabled. Ghostty reuses its render state and iterators. Ratty visits individual cells. The Python host reuses a decoded row after comparing its exact bytes. For a changed row, it checks blocks of six cells at the new byte offsets and decodes only the changed blocks. Both probes use the same cache policy. The [common CPU renderer](raster.py) repaints changed rows and cursor positions into a 960 × 546 Cairo image with Pango glyph layouts. After timing, the harness compares SHA-256 digests of every input, frame, and pixel buffer against the first trial, including warmup frames.

The live test types into a fresh `nvim --clean` in insert mode. The timer starts before writing one key to the PTY. The harness reads through Neovim's cursor-show sequence, feeds the update, decodes the frame, and stops after Cairo flushes the surface. It checks the resulting cursor and typed character. A missing cursor-show sequence raises a timeout. This boundary depends on Neovim's output behavior. The three replay tests start immediately before sending precomputed bytes to the probe. All totals include IPC and Python decoding. Extraction includes serializing the viewport in the probe. The renderer is a test fixture with simplified decorations and a fixed palette. These measurements exclude GPU presentation, compositor scheduling, and physical display latency.

Each replay workload has 192 measured frames per engine. The Neovim run has 252 measured keys per engine, including backspace and Enter. Each of six trials discards the first update. Times below are in microseconds. P50 is the median and P95 uses nearest rank across pooled samples. The [raw latency record](results/v0.7.0/latency.json) includes separate feed, extraction, paint, and total intervals, plus font and package versions.

| Workload | Ratty extraction P50 | Ghostty extraction P50 | Ratty total P50 / P95 | Ghostty total P50 / P95 |
| --- | ---: | ---: | ---: | ---: |
| Progress redraw | 14.87 | 62.69 | 170.62 / 198.58 | 212.89 / 237.71 |
| Log scroll | 15.53 | 65.66 | 1,696.29 / 1,772.28 | 1,749.38 / 1,878.28 |
| CJK scroll | 15.12 | 65.71 | 1,069.85 / 1,115.56 | 1,120.77 / 1,255.50 |
| Live Neovim | 14.92 | 61.38 | 154.38 / 247.04 | 198.63 / 236.13 |

Full-screen painting dominates log and CJK updates. The Neovim median was about 22% lower for Ratty in this local setup. Ratty had a lower P95 for three of the four workloads. Neovim P95 was higher for Ratty. The [v0.2.0 run](results/v0.2.0/latency.json) favored Ghostty at P95 for log and CJK scrolling, so the ordering can change across runs. The comparison covers the two adapters and the common host. A different rendering backend or PTY workload can change the outcome.

## Parse and event throughput

Ratty led in all 24 comparisons on an AMD Ryzen AI Max+ 395 with Linux x86-64. The tables show median MiB/s. Each ratio divides Ratty throughput by Ghostty throughput using unrounded measurements. The records below use the same probe binaries as the latency measurements. The original [16 KiB baseline](results/2026-12-20-16384.json) and [64-byte baseline](results/2026-12-20-64.json) predate the compatibility fixes and optimizations.

Both subprocesses inherited affinity to logical CPU 4. Each run used a fresh 96 × 26 terminal and about 4 MiB of complete repeated patterns. One warmup preceded 21 measured samples per engine, alternating which engine ran first. The harness rejects inconsistent output, differing cells or events, and history over budget. It also checks the complete history of the last pane in the memory test.

Timing covers feeding preloaded data and collecting events. It excludes terminal creation, frame extraction, serialization, and display. Ratty stores scalar values, width markers, and row-local style indices compactly. Indexing, slice iteration, or complex edits can expand a row into owned cells. The frame adapter uses `Cells::visit` to read compact or expanded rows without changing their representation. The results describe headless ingestion on this machine. Applications reading cells frequently should measure their own frame latency.

### With scrollback disabled

See the [16 KiB samples](results/v0.7.0/throughput-0-16384.json) and [64-byte samples](results/v0.7.0/throughput-0-64.json) for every input hash, executable hash, elapsed time, and retained row count.

| Workload | Ratty 16 KiB | Ghostty 16 KiB | Ratio | Ratty 64 B | Ghostty 64 B | Ratio |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Continuous ASCII | 8,391.5 | 2,179.9 | 3.85× | 2,157.3 | 1,535.8 | 1.40× |
| Log lines | 5,063.3 | 1,531.6 | 3.31× | 1,604.3 | 1,129.3 | 1.42× |
| CJK with color | 872.2 | 277.4 | 3.14× | 552.4 | 221.5 | 2.49× |
| Progress redraw | 888.5 | 382.0 | 2.33× | 683.5 | 328.9 | 2.08× |
| Short lines | 669.1 | 159.6 | 4.19× | 424.9 | 146.6 | 2.90× |
| RGB and bold | 604.5 | 249.2 | 2.43× | 392.7 | 227.5 | 1.73× |

### With a 1,000-row history budget

See the [16 KiB samples](results/v0.7.0/throughput-1000-16384.json) and [64-byte samples](results/v0.7.0/throughput-1000-64.json) for every input hash, executable hash, elapsed time, and retained row count.

| Workload | Ratty 16 KiB | Ghostty 16 KiB | Ratio | Ratty 64 B | Ghostty 64 B | Ratio |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Continuous ASCII | 3,350.8 | 886.7 | 3.78× | 1,864.3 | 629.8 | 2.96× |
| Log lines | 2,152.9 | 520.6 | 4.14× | 1,207.4 | 410.3 | 2.94× |
| CJK with color | 783.7 | 212.9 | 3.68× | 526.3 | 182.4 | 2.89× |
| Progress redraw | 891.1 | 380.9 | 2.34× | 698.0 | 336.8 | 2.07× |
| Short lines | 199.5 | 41.1 | 4.86× | 182.1 | 40.2 | 4.52× |
| RGB and bold | 566.1 | 187.2 | 3.02× | 389.9 | 177.1 | 2.20× |

## Private memory

[measure.py](measure.py) samples Linux `Private_Clean + Private_Dirty` from `/proc/PID/smaps_rollup` before constructing 32 panes and after feeding them. The table uses the median increase per pane across three fresh processes from the [16 KiB run](results/v0.7.0/throughput-0-16384.json). The memory test always uses a 1,000-line budget. The filled case sends each pane 600 deterministic varied lines of 80 ASCII characters plus CR/LF. Both retained 575 rows.

| Workload | Ratty KiB/pane | Ghostty KiB/pane |
| --- | ---: | ---: |
| Empty | 16.88 | 28.75 |
| Filled | 306.38 | 493.62 |

The filled run used about 38% less private memory per pane for Ratty. These counters include allocator behavior and runtime pages. Sampling happens before either probe extracts its frame. Expanding the entire history into owned cells can increase Ratty's memory use substantially.

## Tracking regressions

The [nightly workflow](../.github/workflows/compatibility.yml) repeats all four ingestion runs on a shared runner. [The comparison](regression.py) validates workload names, input hashes, chunk sizes, and history budgets before comparing each Ratty-to-Ghostty throughput ratio with v0.9.0 on the same CPU model. The release archive includes both [Ryzen samples](results/v0.9.0/run-1/) and [EPYC samples](results/v0.9.0/epyc/) from [the v0.9.0 extended run](https://github.com/relationalproof/ratty/actions/runs/51145473756). When the CPU model is unknown the report still checks for a ratio below one and leaves version deltas empty. A matching model alone cannot control for compiler, thermal, or scheduler differences. The workflow publishes the table in the job summary and retains raw samples and JSON for 14 days. Each JSON row includes the CPU models, the match flag, and absolute Ratty throughput. Matched runs include both the change in throughput and the change in ratio.

A ratio below 1 or a relative decline greater than 15% flags a workload for review. Shared-runner timing is advisory. To enforce the same thresholds on a controlled machine, add `--fail`. To select another baseline directory, use `--baseline`. Absolute latency and memory require separate measurements. The [local v0.7.0 report](results/v0.7.0/regression.json) raised no review flags across 24 comparisons.

```sh
python3 -B bench/regression.py bench/results/v0.10.0/run-1/throughput-*.json --json build/regression.json
```
