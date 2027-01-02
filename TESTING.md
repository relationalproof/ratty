# Verification and test coverage

## Native Rattle

After the [quick start](README.md#quick-start), run `./check.sh` to check the native library, build the replay consumer, and run the following tests. Ratty uses the Rattle compiler's Rust dialect for the VT and replay sources, with plain Rattle for the cursor and pointer model. The native build keeps proof checks enabled.

| Suite | Checks |
| --- | --- |
| [Cursor and pointer model](experiments/wrap/src/lib.rt) | 100 tests cover the right margin, width one, the largest u16 width, pointer bounds, resize, wide tails, margins, stack depth, image crops, and scrollback pulls. |
| [VT library](vt/src/tests.rs) | 258 tests exercise snapshots, [decoders, placement, and compositing](vt/src/graphics/tests.rs), horizontal margins, selection, search, links, clipboard, prompts, tabs, keyboard and mouse encoding, focus, paste, compact cell visits, wide runs and their split points, cursor origin, line editing, paged eviction, device and mode queries, output events, input boundaries, erasure, screen switching, Unicode, scrollback, invalid data, and queue pressure. ASCII tests cover every byte value in each of 24 positions, shifted slices, partial blocks and control boundaries. Scrollback tests compare pooled and freshly restored rows through page eviction and height changes. A deterministic test inspects 8,000 intermediate edits at widths one through eight and compares final state and event order with byte-at-a-time input. Another test checks wide pairs, cursor bounds, history, and row lengths after 2,000 interleaved resizes and edits. |
| [Replay integration](tests/replay.py) | Sixteen tests cover replay checkpoints in versions 1, 2, 3, and 6, resize before input, mode 2048 reports at EOF, the public consumer, invalid arguments, Linux I/O errors, binary output, chunk sizes, and OSC 7501. They replay 139 terminal-facing fixtures from two initial states, including the whitespace query. Six reply-direction fixtures belong to the program side. |

All 340 total functions have explicit postconditions. `reflow_advance` proves progress and the exact clipped source position. `damage_span` bounds the visible part of a row mask to 64 bits. `placement_end` includes the pixel offset without unsigned overflow. In separate builds, returning an unchanged source position, allowing 65 bits, and returning zero on overflow each failed the corresponding proof. The VT tests compare damage ranges against individual flags up to 65,535 rows and restore a partial scroll across word boundaries.

The eight contracts added in v0.41.0 specify the history boundary on growth, the transfer count on shrink, pending wrap at the right edge, blank row reuse, the height used for width reflow, hard line capacity, a complete layer match, and the bounds for comparing individual layers. Each rejected an independent mutation.

The eight contracts added in v0.40.0 specify the retained source height before narrowing, the start of a destination row after a deferred wrap, and how to recognize and clip saved positions in trailing blanks. The remaining four cover legacy spacing, the 128-byte cluster bound, text presentation selectors, and the available columns for an edit without wrapping. Each proof rejected a separate mutation of its implementation. The shared source coverage run exercised 868 functions and 8,308 of 8,315 lines.

The eight contracts added in v0.39.0 cover the cached height ceiling, row storage capacity, spare pool reconciliation, transfer to history, animation loop limits, frame removal, shifted key codes, and modifier fields. Each rejected an individual mutation in a local AnTT build. The height test checks the cell budget independently with 128-bit arithmetic, including zero dimensions, the maximum integer history request, and fixed and adaptive page sizes after width changes.

The eight contracts added in v0.38.0 cover in-bounds cursor columns, cropping before a trim, retaining every row during a width change, resetting spare storage, vertical image scaling, choosing the earliest animation deadline, and two Kitty keyboard fields. Each rejected an individual implementation mutation. Border drag tests compare the direct and general resize paths across history limits and 64-row damage boundaries. Repeated screen switches check restored keyboard flags, contents, damage, and snapshots.

The eight contracts added in v0.37.0 cover bulk growth, top-aligned scroll counts, both cursor columns, spare row capacity, keyboard stack depth, numeric key terminators, source rectangle dimensions, and clipped cursor anchors. Each rejected an independent mutation in a local AnTT build. For example, a strict inequality at the growth threshold fails when the viewport doubles. Counting only the rows above the bottom margin omits the last row and fails the scroll count contract.

The 25 contracts added in v0.36.0 cover single-row resizing, full scroll regions, erase bounds, cursor commands, control string terminators, physical key routing, animation frames, and image placement. Each rejected a separate implementation mutation. The restored model passed 89 tests. The VT suite checks the physical key classifiers against the protocol mappings for every 16-bit input.

The 25 contracts added in v0.35.0 cover direct height transfers, bottom-row detection, default margins, mode reports, cursor commands, edits, keyboard and pointer input, clipboard fields, and Kitty image deletion and replacement. AnTT rejected a separate incorrect implementation for each contract. The restored model passed 81 tests. The VT suite compares the 16-bit command classifiers with independent tables and checks transfer limits using widened arithmetic.

The 25 contracts added in v0.34.0 cover OSC 133 markers, SGR flags and color fields, status responses, Sixel limits, and Kitty replies and image selection. AnTT rejected an independent implementation mutation for each contract. The restored model passed all 73 tests. VT tests cover the complete 16-bit input domain of each new unary mapping and classifier, plus boundary cases for larger inputs.

The 25 contracts added in v0.33.0 cover ANSI and DEC modes, cursor parameter counts, device attributes, snapshot base versions, and legacy and Kitty keyboard encoding. Local AnTT checks rejected one independent implementation mutation per contract. After restoring the original functions, all 67 model tests passed. VT tests check the new single-input classifiers and mappings over the full 16-bit domain. The two-input parameter check also covers the largest unsigned 64-bit count.

The 25 contracts added in v0.32.0 cover keyboard mappings, pointer tracking, paste handling, CSI edit parameters, and clipboard limits. Local mutation tests made one incorrect change per function in separate builds. All 25 builds failed the corresponding postcondition. The VT tests independently check every u16 code for the new key and input tables, plus clipboard sizes through the largest u64 value. Additional tests compare batched CRLF runs with single-byte input, including blank rows, delayed wrap, history counts, REP, and damage. A retained alternate screen must leave primary history transfers unchanged.

The 25 contracts added in v0.31.0 cover Kitty transfer fields and identities, saved mode and cell validation, SGR color and underline parameters, and half-open erase intervals. Each contract rejected a separate implementation mutation in local AnTT builds. Independent tests check every u16 code for ANSI palette mappings, command fields, saved modes, and annotation anchors. Image tests compare repeated paints after reusing the same image and placement IDs. They also track shared anchors as rows enter and leave history.

The 25 image contracts cover bitmap bounds, PNG format and chunk checks, Sixel bands and raster attributes, Kitty transfers, and clipped or merged rectangles. Changing one result or boundary at a time caused each of the 25 proofs to fail. The VT tests independently check all 65,536 color type and bit depth pairs, every Sixel byte, and byte ranges near the largest u32 and u64 values. These contracts cover individual operations. The full decoders also rely on the parser, decompressor, and buffer checks.

The 25 input and cursor contracts cover keyboard encoding, mouse reporting, restored state, cursor positioning, margin checks, and erase ranges. AnTT rejected a separate implementation mutation for each new function. The shared tests check all 65,536 u16 identifiers against independent mappings and compare edit endpoints with widened arithmetic. The fast paths for color and erase are compared with zero-padded parameters at every split point. Direct height changes use a saved-cursor control to exercise the general transfer calculation.

The input and image contracts cover mouse wire offsets and button codes, selection endpoints, image placement, frame indexing, storage, composition, and playback. Local mutation tests changed one implementation boundary or result in each of the 20 functions. All 20 failed the corresponding postcondition. Independent VT tests check all u16 mouse button values, frame deletion with root promotion, and image geometry against widened arithmetic.

The Unicode contracts bound three-byte UTF-8 scalars, the one-based Hangul syllable index and the non-control scalar stored for REP. Shared tests compare the predicates with the standard library over all scalar values, surrogate values and the first out-of-range value. Reflow contracts check remaining columns, reuse of an intact hard line and the minimum extent below the cursor. Snapshot contracts bound the unread field length, checksum space, horizontal margins and style attributes. Local negative tests changed one boundary or result in each of these ten functions. AnTT rejected all ten changes.

Ten other scalar contracts check history capacity, available rows during growth, reflow reservation and minimum extent, snapshot size, scroll regions, animation indices, event slots, legacy REP source positions, and the optional right-edge restore policy. Separate mutations broke the exact fit, returned missing rows beyond the available pool, dropped a viewport from the reservation, ignored the cursor extent, lowered a valid host limit to zero, rejected a one-row region, accepted a past-the-end frame, ignored queued events, dropped a pending REP source, and restored wrap without a pending flag. Each mutation failed the corresponding proof.

The reflow contracts cover the viewport start and the retained predecessor row. The damage contract bounds the right shift for an inclusive mask. Snapshot contracts check a nonzero version against a ceiling and account for the four-byte length prefix without relying on unsigned wraparound. In separate builds, ignoring the height, dropping the predecessor, shifting by 64, accepting version zero, and omitting the length prefix each failed its proof. These statements cover the scalar calculations. VT tests exercise the callers and compare batched ASCII scrolling with byte-at-a-time input through history eviction and screen switches.

`height_boundary` proves that the retained grid and its preceding history conserve rows during a shrink before eviction. `spare_slots` proves that available cache capacity accounts for both history and already pooled rows, even when the two inputs would overflow a u64 sum. Removing the transferred rows from the first calculation and ignoring the pool in the second each caused AnTT to reject the modified model. These proofs cover arithmetic used by the VT implementation. They do not prove the container operations.

`trim_floor` proves that a shrink retains at least the requested height and keeps the active cursor row before moving rows to history. It gives the smallest bound meeting both conditions. Removing the extra row for the zero-based cursor index caused AnTT to reject the implementation.

`next_placement` proves the exact increment and rollover to zero. `placement_rank` proves that named IDs sort before automatic IDs even at the u32 boundary. Changing the rollover to one or letting the two ranges overlap caused AnTT to reject the implementation.

`placement_offset` proves that an offset stays inside a nonempty cell. `select_frame` preserves a valid index for invalid requests and converts valid one-based requests to zero-based indices. `restart_clock` recognizes both transitions out of the stopped state. AnTT rejected mutations that returned zero on overflow, excluded the last frame, or missed the transition to playing.

`complete_loop` and `frame_elapsed` prove that animation counters saturate at the maximum u32 value. `loops_exhausted` proves that playback parks exactly when the configured limit is positive and the completed count has reached it. AnTT rejected mutations that skipped a loop increment, ignored elapsed time, or used a strict comparison at the limit.

`erase_start` and `erase_end` extend an erase range to include both halves of a wide cell. `reflow_extent` retains the shortest prefix containing the text and both cursor positions. `height_eviction` splits the removed rows between history and the old viewport. `frame_delay` computes the remaining delay and returns zero for a due frame. AnTT rejected three mutations that skipped the wide owner, ignored the saved cursor, or miscounted evictions.

`reflow_pair` proves that translating two columns in one compact copy preserves their distance and strict order. Mapping both columns to the left destination failed the proof. `reflow_split` proves that the viewport starts at the same row in the emitted stream and the retained suffix. `recycle_page` proves that a full history stays within budget when one evicted row becomes the replacement and the others become spares. The tests compare chronological contents after every append for page sizes one through five. `copy_codes` proves equality of the complete source and destination slices after a compact reflow copy. `archive_row` proves that the old viewport row is appended to the exact history sequence and the replacement takes its place. When a variation selector widens a glyph at the margin, `install_wide` proves that the destination slice receives the head and tail in order and returns both displaced cells. Writing the head to slot one failed the glyph postcondition. The caller still chooses the slice, constructs the cells, and maintains their annotations.

During reflow, `retain_row` specifies the eviction batch and proves that retained rows plus evicted rows equal the previous count plus one. It also bounds retained storage and preserves the visible rows once the viewport is full. A mutation that changed the retained count failed the conservation check. `reflow_spare` accounts for newly wrapped rows above the cursor. `reflow_rows` proves that the final row count covers both the viewport and the emitted rows. [VT tests](vt/src/tests.rs) check the retained text across four page and history configurations. For each append, `enqueue_row` proves the exact remaining sequence after an optional front eviction and returns the displaced row. Inserting the incoming row at the front failed the suffix postcondition. `evict_rows` and `append_reflow` prove the retained suffix and the identity of the last displaced row across a multirow batch. `partition_rows` proves that history and the viewport are the exact prefix and suffix of the retained sequence. Removing one fewer row failed the order and boundary proofs. Splitting at zero instead of the viewport start failed the viewport proof.

`resize_column` proves when a pending wrap becomes an ordinary cursor position. `wide_placement` proves that a retained wide head has room for a tail after reflow. Changing its wrapped destination from column zero to the old column caused AnTT to reject the head postcondition. `push_stack` verifies that a push evicts the oldest slot exactly at capacity. `pop_stack` proves that a pop restores the default slot if it consumes the entire stack. Both compute an exact resulting depth between one and eight. Changing the full-stack eviction flag to false caused AnTT to reject the eviction postcondition. The VT tests verify the retained flag values after overflowing and draining the stack. `line_step` verifies the next row, conditional scroll, and delayed wrap reset. `advance_origin` verifies circular scroll progression and bounds. `rgba_span` bounds RGBA byte offsets for a surface of up to 16,777,216 pixels. `can_append_damage` checks the 64-region limit. `image_budget` proves saturating byte accounting. `clipped_span` bounds edits by the requested size and remaining destination extent. `next_frame` proves advancement, wrapping, and holding preserve a valid animation index. `source_span` proves a cropped source extent is positive and bounded by the remaining pixels. `height_pull` bounds a vertical resize by both available history and new space. The updated history count plus the number of pulled rows equals the original count. For a nonzero axis length, `report_cell` converts a zero-based pointer index to a one-based coordinate bounded by the axis length. Given a valid column and a pending flag only at the right margin, `print_one` specifies the next column, delayed wrap, and whether to wrap before drawing. `after_csi` models CUU, EL, and SGR. During development, changing CUU and EL to preserve pending wrap made AnTT reject the postcondition for final byte 65 with pending wrap enabled. The scalar path checks the preconditions at runtime. Bulk ASCII and wide-pair paths have separate tests, including byte-by-byte comparisons with expanded rows. The new contracts cover cursor clamping, the adjacent tail index for a wide head with room, ordered in-bounds scrolling margins, and keyboard pop depth before restoring the default slot. `resize_row` clamps absolute rows after history eviction, `reflow_span` proves progress and bounds for both ends of a compact copy, and `history_limit` specifies the effective page budget including disabled history. The proof does not extend to all VT transitions, parser compatibility, Unicode, or I/O.

## Snapshot validation

[Cross-process checkpoint tests](tests/checkpoints.py) combine 60 operations on small grids, split at a random byte, and compare the resumed dump with uninterrupted replay. Routine fuzz checks run 512 cases with seed 20261222. Scheduled and manual jobs add 5,000 cases using the UTC date. Reproduce with `python3 -B tests/checkpoints.py --seed 20261222 --cases 5000`.

[ABI checkpoints](tests/abi_checkpoints.py) pass the middle of each stream through the Python binding. A native replay snapshot supplies the initial state. ABI 1 resizes the terminal, drains mode reports, accepts more input, and writes a second snapshot. The test compares this entire envelope and the final native dump against a native control. Inputs include compressed Kitty transfers and Sixel palette updates. Run `./check.sh --strict --fuzz` for 512 cases with seed 20261223. Scheduled and manual runs add 5,000 with the UTC date.

The v0.34.0 Linux x86-64 package preserved all 5,000 snapshot round trips with seed 20261228. When the older library performed the resize and continued the session, 4,997 checkpoints matched. Cases 1256, 3021, and 4462 differ because v0.34.0 carries pending wrap through a saved cursor clipped above the viewport. Applying just the saved cursor correction to a local v0.34.0 build made all 5,000 continuations match. The current ABI and native replay also matched all 5,000. Use the commands below with `--seed 20261228` to reproduce the comparison. Rebuild the current replay before loading the older library.

The [cursor comparison](bench/test_oracles.py) checks 96 combinations against libghostty-vt, including single-column displays. It compares the viewport after resize, the position reply, and the next write for active and saved cursors separately.

The v0.33.0 Linux x86-64 package matched all 5,000 snapshot round trips and all 5,000 continuations with seed 20261227. To repeat this run, use the commands below with `--seed 20261227`.

The v0.32.0 Linux x86-64 package matched all 5,000 snapshot round trips and all 5,000 continuations with seed 20261226. To repeat this run, use the commands below with `--seed 20261226`.

The v0.31.0 Linux x86-64 package matched all 5,000 snapshot round trips and all 5,000 continuations with seed 20261225. To repeat this run, use the commands below with `--seed 20261225`.

The v0.30.0 Linux x86-64 package matched all 5,000 snapshot round trips and all 5,000 continuations with seed 20261224.

The v0.29.0 Linux x86-64 package preserved all 5,000 snapshot round trips with seed 20261224. When it processed new input, 4,903 continuations matched. The other 97 differed because v0.29.0 restored autowrap on exit from the alternate screen under DEC 1049. Applying only the [autowrap fix](https://github.com/relationalproof/ratty/commit/f4cf369845bf9477040e356118b5268eb8d9cc64) to v0.29.0 made all 5,000 continuations match. Both versions read snapshot formats 1 through 6.

To reproduce a comparison, set `RATTY_LIBRARY` to the extracted library from that release. The second command reports all differences and exits with a nonzero status if it finds any. Without `--keep-going`, the test stops at the first difference.

```sh
python3 -B tests/abi_checkpoints.py --seed 20261224 --cases 5000 --round-trip-only
python3 -B tests/abi_checkpoints.py --seed 20261224 --cases 5000 --keep-going
```

The [release handoff test](tests/release_handoff.py) builds v0.40.0 at commit `a71e2db` alongside the current checkout. It starts with each of the six snapshot fixtures, moves the handoff across every byte of a continuation in both directions, then compares serialized state, text, events, and encoded input. The 362 cases also compare three resizes and additional writes. Image cases check animation state and painted pixels. The test rejects identical binaries.

To reproduce on Linux x86-64, place the two checkouts next to the same pinned OSC dependency and build each ABI library with Rust 1.99.1. Run these commands from the current checkout.

```sh
../ratty-previous/abi/build.sh
./abi/build.sh
python3 -B tests/release_handoff.py ../ratty-previous/build/abi/libratty.so.1 build/abi/libratty.so.1
./bench/release_gate.sh ../ratty-previous/build/abi
```

The [release gate](bench/release_gate.py) compiles the [same driver](bench/release_probe.rs) against both optimized portable Rust libraries. Every compatibility job pins the pair to one Linux CPU. Four height workloads exercise primary, alternate, scrollback, and hidden primary screens. Two more measure short lines and status redraws. This check measures portable code separately from native Rattle benchmarks.

Each process warms up for three batches and times 31 batches of 128 cycles each. A resize cycle visits 16, 40, and 26 rows. Every final snapshot must match across both versions and all trials of its workload. The two processes alternate starting order over 12 pairs. The gate flags P50 increases above 15% or P95 increases above 25% in at least 10 pairs. It repeats flagged workloads once and fails if the same percentile exceeds its budget again in at least 10 pairs. The compatibility artifact includes raw batch times, paired changes, and binary and snapshot digests in `release-gate.json`.

To check an older Linux x86-64 ABI 1 package, extract the trusted library and run the following command with the current replay binary and bindings. The `--round-trip-only` check restores and reserializes each checkpoint through ABI 1 before feeding the remaining bytes to native replay. Use `--legacy-reader` only with a matching older library. A newer format must return `RATTY_VERSION`. The test counts these refusals separately and checks that the sender can continue from each refused image. With seed 20261224 the v0.25.0 library matched 2,895 round trips and correctly rejected 2,105 version 6 snapshots. With the earlier corpus and seed 20261224 the v0.19.0 library matched 4,892 round trips and correctly rejected 108 version 5 snapshots. The v0.12.0 library preserved 5,000 checkpoints across all three formats with seed 20261224. The default check still compares processing new input. The older library differed in 34 of those sessions. Applying only the pending wrap fix for alternate screens to v0.12.0 resolved all 34 differences.

```sh
RATTY_LIBRARY=/path/to/libratty.so.1 python3 -B tests/abi_checkpoints.py --round-trip-only --legacy-reader 5 --cases 5000 --seed 20261224
```

[Cross-platform exchanges](tests/exchange.py) send 123 replay snapshots per destination from Linux to Windows and macOS. The destination checks its own serialization against the received bytes, resizes the terminal, consumes additional input, and compares the new snapshot with a second continuation through the hybrid ABI 1 library. It returns the library snapshot to Linux. Linux checks all returned bytes and compares both the final snapshot and styled cell dump against replay without the second checkpoint. See [the cross-build guide](CROSS.md#exchange-snapshots) for the commands.

[Native tests](vt/src/tests.rs) restore between bytes of UTF-8, OSC, CSI, DCS, and APC streams. They check queued events, both screens, history, and resize after restoration. A legacy checkpoint with no REP source must keep that register empty when the cursor moves next to text and the state passes through version 6. Tests also truncate and mutate images, recomputing checksums to exercise the inner decoder. [Replay tests](tests/replay.py) resume in separate processes at every split of a mixed stream and check the [version 1 fixture](tests/fixtures/replay-v1.hex).

For interactive sessions and the two new margin and column groups, the Ratty probe re-encodes the restored image, compares the visible state and history after each write or resize, and continues from the restored state. The libghostty-vt process runs continuously. Events are compared before restore because the probes already drained them. Native tests cover undrained events. See [the image format](SNAPSHOT.md).

### Native release gate

The [native comparison](bench/native_gate.py) uses the same starting order, budgets, and confirmation rule as the portable gate. Each compatibility job builds both native probes from source and pins measurements to one CPU. A failure requires the same metric to exceed its budget in at least ten of twelve pairs in both attempts. Output differences fail immediately. The report in `build/native-gate.json` contains binary digests, output signatures, per-pair timings in nanoseconds, and the decision for each metric.

- The 24 input cases time a 4 MiB workload per process. The gate compares final frame bytes by digest and uses a 15% budget for elapsed feed time.
- Four image scenes measure full and incremental painting over 31 frames after warmup. Each frame must match a full repaint. The pixel stream, damage areas, and storage counters must also agree across builds.
- Each live pair measures 93 height changes and six Neovim runs per build. The resize driver compares every frame. The PTY driver compares the input, terminal frames, and rendered pixels. The gate measures resize, Neovim feed, and total offscreen latency.
- Image, resize, and live metrics use 15% for P50 and 25% for P95. All 46 metrics are evaluated separately.

Use the [benchmark prerequisites](bench/README.md#reproduce-the-comparison) including Cairo, Pango, and Neovim. Run from the current checkout with v0.40.0 in the sibling directory.

```sh
./bench/build.sh
(cd ../ratty-previous && ../rattle/rattle/build/bazel build //bench:ratty_probe)
/usr/bin/python3 -B bench/native_gate.py ../ratty-previous/bazel-bin/bench/ratty_probe
```

### Cross-CPU performance

The [CPU comparison](bench/cpu_gate.py) runs after the native gate. By default it uses the first, middle, and last logical CPUs in the sorted Linux affinity mask, or every available CPU when fewer than three are available. These CPUs can share physical hardware. Pass `--cpus` followed by distinct CPU numbers to reproduce a particular run.

```sh
python3 -B bench/cpu_gate.py ../ratty-previous/bazel-bin/bench/ratty_probe
```

Each CPU runs 14 metrics against the previous release. Four measure short lines in 64-byte and 16 KiB chunks with zero or 1,000 rows of history. Two more workloads alternate heights of 16, 40, and 26 rows on a 96-column screen. They use 600 numbered lines or 600 short rows. After one warmup cycle, each trial records P50 and P95 over 93 changes plus P95 for each target height. Every frame must match between engines. The output digests must also agree across CPUs and trials.

The gate uses the native budgets and confirmation rule on each CPU. A metric fails when the same workload and metric show a confirmed regression on more than half of the selected CPUs. The report in `build/cpu-gate.json` retains each CPU's results, including isolated regressions. Its summary uses the median of the final per-CPU percentage changes. The original single-CPU gate still runs independently.

### Portable repaint batches

After building both portable ABI libraries with the same toolchain, run `./bench/repaint.sh ../ratty-previous/build/abi`. The [portable workflow](.github/workflows/ports.yml) publishes `repaint.json` on x86-64 Linux, ARM64 Linux, and Apple Silicon. Linux pins the process to one logical CPU. macOS uses the system scheduler.

The [probe](bench/repaint.rs) paints two overlapping images, verifies their pixels against a full render, and checks that repeated calls produce no damage. It tests both the entire layer range and a range that hides the top image. The `all` and `lower` cases measure 1,048,576 calls to `ImageSurface::repaint` per batch. A third case measures 8,192 edits on a different row, each with a carriage return, a cursor-bracketed character, and a repaint. Two more cases, `last-all` and `last-lower`, compare the new `repaint_last` method with passing the same range to `repaint` on v0.40.0. Each batch has 1,048,576 calls. The probe chooses the method outside the timed loop. These cases measure the benefit for callers that reuse their layer selection. The other three cases use the existing API on both releases. Times are nanoseconds per batch. Divide by the corresponding `calls_per_batch` value for the mean time per iteration. The driver drops the first batch, then compares P50 and P95 across 31 batches in each of 12 alternating pairs. These percentiles describe batch times. The [native gate](#native-release-gate) still times individual frames.

Pixel differences and invalid samples fail the job. The portable report records timing flags using the paired release budgets and confirmation rule. The flags are informational while we establish performance across hosts.

### CPU trends across releases

Run `python3 -B bench/cpu_trend.py` after the CPU comparison. The default history includes the unmodified [v0.32.0 gate](bench/results/v0.32.0/cpu-gate.json), [v0.33.0 gate](bench/results/v0.33.0/cpu-gate.json), [v0.34.0 gate](bench/results/v0.34.0/cpu-gate.json), [v0.35.0 gate](bench/results/v0.35.0/cpu-gate.json), [v0.36.0 gate](bench/results/v0.36.0/cpu-gate.json), [v0.37.0 gate](bench/results/v0.37.0/cpu-gate.json), [v0.38.0 gate](bench/results/v0.38.0/cpu-gate.json), [v0.39.0 gate](bench/results/v0.39.0/cpu-gate.json), and [v0.40.0 gate](bench/results/v0.40.0/cpu-gate.json) followed by the current gate. The driver pins all nine published reports by SHA-256. The first digest identifies the legacy report whose processor model comes from the same job's [regression report](https://github.com/relationalproof/ratty/releases/download/v0.32.0/regression.json). New gates record the processor model directly. To compare more releases, pass the gate JSON files in chronological order.

The driver checks binary and frame digests, recomputes trial statistics, and validates confirmation decisions before writing `build/cpu-trend.json`. Each metric uses the median of the final attempt on each logical CPU, followed by the median across CPUs. The report keeps the gate's paired percentage separately. For each adjacent pair of reports, the processor model, shared probe digest, and output digest must match. Otherwise both historical percentage changes are null.

- `anchor_change_pct` measures the time change for the same probe across the two runs.
- `elapsed_change_pct` compares the two releases' current probes. Positive values mean the later probe took longer.
- `comparable_ranges` lists consecutive runs of two or more comparable reports for each metric. Each range includes the zero-based indices of its first and last reports and the elapsed time change between their current probes. A gap ends the range for the affected metric. For example, v0.33.0 and v0.34.0 ran on the same CPU model and form a range even though v0.32.0 used a different model.
- `cumulative_elapsed_pct` compares the first and last current probes for each metric. It stays null when any intermediate comparison is unavailable, even if the first and last CPU models match.

Shared runners vary in load and available CPU time. Use anchor drift to judge the timing change. The trend report provides context and leaves the paired regression thresholds unchanged.

## Reference comparisons

After the [quick start](README.md#quick-start), use the Rust 1.99.1 toolchain and install xz, tmux, less, fzf, and libpng development files (`libpng-dev` on Ubuntu). The [public build](tools/compat.sh) downloads and verifies five release archives. All generated tools stay under `build/public`. The native checks work independently of the reference build.

```sh
rustup toolchain install 1.99.1 --profile minimal
export RUSTUP_TOOLCHAIN=1.99.1
./check.sh --reference --strict --fuzz
```

The [CLI adapter](tests/reference.py) compares 36 new public baseline sessions and nine focused cases at 96 × 26. The baseline replaces the private v0.1.0 inputs. The two sets of 36 sessions differ in content. Both ordinary and single-byte reads must produce identical Ratty dumps. The reference uses the public C API to compare text, foreground, background, style flags, cursor coordinates, visibility, pending wrap, history length, status, and reply byte count. The CLI represents a blank as a space. The strict probe distinguishes the two.

The probe's internal `--dump` format starts with seven decimal fields separated by spaces and terminated by LF. They give x, y, cursor visibility, pending wrap, history length, status, and total reply bytes. Each row-major cell follows with little-endian foreground u32, background u32, flags u16, UTF-8 byte count u32, and text. Colors use indices 0 through 255, 256 for default, and `0x01RRGGBB` for RGB. The dump omits underline type and color, soft wrap, and cell kind. It is unsuitable for restoring sessions.

Run `python3 -B experiments/replay.py` after building the probes to inspect nine edge cases with additional write boundaries.

## Graphics and clipboard comparisons

The [graphics suite](bench/test_graphics.py) runs 118 fixed cases and 64 indexed cases with seed 7501. The strict check verifies [182 sessions and 1,023 checkpoints](bench/graphics.json) by group. The probes compare PTY replies, complete text frames, stored RGBA8 pixels, and placement rectangles after each operation. Ratty resumes from its image before querying the pixels. The reference uses a libpng callback. The native path uses the pinned Rattle zlib library and Ratty's PNG decoder. A [separate compositor](bench/pixels.py) derives expected RGBA pixels from libghostty-vt data. It compares 7,785,440 pixels per renderer across the routine suite. The full renderer resumes after each step. The incremental renderer continues uninterrupted and must report no damage on a second identical repaint. The comparison uses a transparent background and nearest-neighbor sampling.

A [sampling test](vt/src/graphics/surface/tests.rs) compares 4,290 source and destination size pairs with direct integer division at clipped origins and damage boundaries. [Playback checks](bench/test_oracles.py) separately cover 192 single-image schedules and 144 two-image schedules. In each two-image case the host restores Ratty just before changing the first image. It checks both images and the earliest deadline against uninterrupted libghostty-vt at 14 points.

[99 Sixel fixtures](bench/test_sixel.py) exercise default registers, HLS, RGB, repeats, overprinting, and transparent bands through the public [libsixel 1.10.5 decoder](https://github.com/libsixel/libsixel/tree/v1.10.5). The build verifies the source archive and compiles the decoder into the local build directory. The default color cube varies across releases. For example, register 17 has blue value 51 in Ubuntu 24.04's 1.10.3 and 42 in 1.10.5. The tests reserve palette index 255 for untouched pixels. [Native checks](vt/src/graphics/tests.rs) also cover aspect scaling, virtual tiles, and animation timing. Strict CI checks the [graphics benchmark](bench/README.md#image-compositor-and-memory) for output and resource drift. Timing deltas on matching models are advisory.

Run the following command after building both probes to reproduce a nightly graphics run. Replace the seed with the UTC date recorded in the workflow. Each case has an independent random stream keyed by its seed and index. The workflow runs these additional 1,000 sessions alongside the VT and interactive workloads.

```sh
RATTY_GRAPHICS_SEED=20261222 RATTY_GRAPHICS_CASES=1000 python3 -B bench/test_graphics.py Graphics.test_seeded_sessions
```

[OSC 5522 checks](bench/test_annotations.py) compare ten sequences under BEL and ST at chunk sizes of 1, 7, and 16,384 bytes. The probes use synthetic clipboard contents. No OS clipboard is involved.

## C library checks

The [hosted Rattle workflow](.github/workflows/native.yml) runs ABI 1 checks on Linux x86-64 with `RATTY_ABI_BACKEND=rattle`, including calls on foreign threads and 5,000 cross-process snapshot handoffs. See the [reproduction steps](ABI.md#hosted-rattle-on-linux-x86-64).

Run `./abi/check.sh` after the [host prerequisites](ABI.md#build-and-link). It verifies all 23 exported names, checks C struct layouts, exercises the shared library with the six fixtures for versions 1 through 6, and builds and runs the example as C and C++. The [strict job](check.sh) also runs [the ctypes adapter](bench/abi_input.py) against libghostty-vt for the same 138,120 input events as the native probe. The two counts are separate executions of one corpus. The shared source coverage table excludes the C glue and ABI layer.

## Host input comparisons

The `--strict` check runs [the input suite](bench/input_check.py) against the public libghostty-vt key, mouse, paste, and focus encoders. Both probes receive the same mode changes and host events. The suite compares every returned byte and logs up to 12 differences per group. Any mismatch or change in group size fails the run. The [feature matrix](COMPATIBILITY.md) breaks down the 138,120 events by group.

```sh
python3 -B bench/input_check.py --json build/input.json
python3 -B bench/test_tui.py
```

The [eight TUI tests](bench/test_tui.py) use a real PTY for Bash Readline, fzf, Neovim, less, and less inside an isolated tmux server. They send host events through each encoder and check the resulting application state on screen. The [nightly loop](bench/README.md) runs 512 cycles each of Neovim edits and undo, less navigation, and Bash bracketed paste and command execution. Both probes receive identical PTY traffic and host requests.

## Public features and modes

Run `python3 -B bench/test_oracles.py` after building the probes to compare the reference OSC and SGR parsers and standalone mode and size encoders with terminal events and cells. The [cross workflow](CROSS.md) also exercises all 23 ABI implementations from native test executables on both destination hosts.

Run [the WebAssembly comparison](bench/README.md#reproduce-the-comparison) separately with `./bench/wasm.sh` after building the native probes. It tests the five Wasm-only reference helpers and compares 23,760 key events and two focus events.

`python3 -B bench/inventory.py` checks the exact native stderr callback bytes and all public mode declarations, compares full frames at every step, and verifies the generated inventory against [the checked-in report](bench/inventory.json). `python3 -B bench/test_annotations.py` checks link targets, prompt and input regions, clipboard operations, selections, and search. The clipboard host always replies with the fixed text `ratty` and never accesses a real clipboard. See [the coverage definitions](COMPATIBILITY.md#measuring-coverage).

## Deterministic differential fuzzing

[The generator](bench/fuzz.py) addresses each session by generator version, seed, and zero-based case index. Version 1 seeds a fresh Python Random instance with the string `ratty-1-SEED-INDEX`. The [golden test](bench/test_fuzz.py) checks the first eight input sequences. Each case chooses a history budget of 0, 1, or 1,000 rows and a write chunk of 1, 2, 7, 64, or 16,384 bytes. The four profiles cover Unicode reflow, cursor and style edits, split tokens across resize with size reports, and alternate screens with host queries.

Each VT operation yields a full frame and an ordered event trace. Writes are split inside each probe before that checkpoint. The first unequal frame fails the run. The [compatibility workflow](.github/workflows/compatibility.yml) checks 4,096 sessions each for seeds 7501 and 20261221. These sessions are counted separately from the strict report. The generated workload covers a subset of VT operations. Scheduled runs at 03:17 UTC and manual dispatches also run 100,000 sessions with seed 7501. This includes the same first 4,096 sessions for that seed.

Version 2 wraps version 1 operations with a separate deterministic stream seeded by `interactive-2-SEED-INDEX`. It negotiates keyboard, mouse, focus, and paste modes, mixes encoded host events with output and geometry changes, then checks encoding again after disabling the modes. Each host operation compares the exact returned bytes. Routine CI checks 1,024 sessions using seed 7501. Scheduled and manual runs add 10,000 sessions seeded by the UTC date in YYYYMMDD format. The log records the actual seed.

```sh
python3 -B bench/fuzz.py --seed 7501 --cases 4096
python3 -B bench/fuzz.py --seed 7501 --cases 100000
python3 -B bench/fuzz.py --interactive --seed 7501 --cases 1024
python3 -B bench/fuzz.py --interactive --seed 20261222 --cases 10000
python3 -B bench/fuzz.py --seed 7501 --case 2962
python3 -B bench/fuzz.py --seed 42 --cases 100 --output build/trial
```

On failure the default output directory is `build/fuzz`. The runner first saves `original.json`. It drops the suffix after the first mismatch, deletes spans of operations, reduces writes by Unicode scalar or split fragment, then tries deleting operations again. Candidates must preserve the set of differing fields and UTF-8 validity. The reducer has a budget of 512 candidate checks. It verifies the reduced result again before saving `minimized.json`. The output can retain unnecessary steps and does not prove a unique root cause.

Both JSON files include the version, seed, case, history, chunk size, ordered steps, and observed failure. A step contains either a hex `write` or a `resize` array with columns, rows, and optional cell dimensions in pixels. Version 2 also accepts hex `input` operations. During reduction, host events are indivisible. Replay reads those exact operations without regenerating the case. A mismatch exits with status 1. After a fix, both replays should exit with status 0.

```sh
python3 -B bench/fuzz.py --replay build/fuzz/original.json
python3 -B bench/fuzz.py --replay build/fuzz/minimized.json
```

Download the **compatibility** artifact from the corresponding Actions run for the strict report, mode inventory, input counts, nightly performance samples when available, and any failure files. Rebuild the probes at the same revision before replaying. Artifacts expire after 14 days.

## Coverage gate

For coverage alone, run the following from the Ratty checkout with rustup installed. The [coverage workflow](.github/workflows/coverage.yml) uses Rust 1.99.1.

```sh
./tools/bootstrap.sh --coverage-only
rustup component add llvm-tools-preview
host=$(rustc -vV | awk '/^host:/ {print $2}')
export PATH="$(rustc --print sysroot)/lib/rustlib/$host/bin:$PATH"
./tests/coverage.sh
```

To include native verification, run `./check.sh --coverage` with rustc supporting edition 2024 and matching LLVM tools. The local run used rustc 1.99.1 and LLVM 23. Set `LLVM_COV` and `LLVM_PROFDATA` to select specific executables. The [script](tests/coverage.sh) writes the summary and annotated source to `build/coverage/report.txt` and `build/coverage/lines.txt`.

| Metric | Required | Measured on December 31, 2026 |
| --- | ---: | ---: |
| Lines | 99% | 99.92% |
| Functions | 100% | 100% |
| Regions | 97% | 99.28% |

LLVM instruments the shared VT and replay sources plus a line-preserving copy of the cursor and pointer model with proof annotations removed. It excludes the OSC dependency, test code, toolchain, and external libraries. Install the zlib development package (`zlib1g-dev` on Ubuntu) for the [host adapter](tools/zip.rs). Native builds test the Rattle zlib implementation directly. This measures the Rust compatibility build. Rattle machine code, AnTT proofs, and branch coverage have no LLVM percentage here.

## Portable input and live terminals

The [input corpus](bench/input_check.py) contains 138,120 events in 99 sessions. The [cross-platform checks](CROSS.md#native-input-comparison) compare native Rattle probes on Windows and macOS with a public Linux libghostty-vt reference, then check the Python binding on every ABI platform. The reference is regenerated in memory on every strict Linux run. The [paste checks](bench/test_substitution.py) additionally compare mode-aware approval and actual PTY callback bytes using synthetic text.

The [live PTY test](tests/live_pty.py) uses a POSIX terminal pair on Linux and macOS and requests the ConPTY backend explicitly on Windows. A Python child checks its terminal handles. The host waits for a visible prompt, resizes both endpoints to 91 × 28, and submits a key, a paste, and Enter. The child echoes the received text and the operating system's reported dimensions. The test checks the rendered screen and child exit status. Mouse and Kitty key sequences are compared separately in the input corpus.

## Unicode conformance

The native tests run all 766 cases from [GraphemeBreakTest.txt](https://www.unicode.org/Public/17.0.0/ucd/auxiliary/GraphemeBreakTest.txt) against the streaming API. Each scalar has an expected boundary flag under [UAX #29 revision 47](https://www.unicode.org/reports/tr29/tr29-47.html). The test resets state between cases. Separate terminal tests check split UTF-8, emoji presentation, Hangul, regional indicators, Indic conjuncts, and the 128-byte cell limit. Control handling, isolated marks, unsupported variation selectors, and display widths follow terminal policy.

The [standalone width check](bench/test_oracles.py) sends 272 blocks of 4,096 code points to both probes and excludes all 2,048 surrogates. It compares each of the 1,112,064 scalar widths with `ghostty_unicode_codepoint_width`. Ratty builds on Unicode 17.0 W and F ranges, including reserved positions, and applies explicit display overrides for the pinned reference. The public `codepoint_width(ch)` function reports standalone width. Measuring a string requires applying the terminal's clustering and presentation rules.

The screen tests also replay all 766 segmentation vectors as byte-at-a-time terminal input in both modes at columns 1, 95, and 96. These 4,596 comparisons use the reference frame and cursor report as the display oracle. For example, the terminal joins an Indic consonant after a stored linker even when the base is a Latin letter. The streaming API still applies Unicode GB9c.

The checkpoint test splits 18 sequences at every interior byte boundary in both modes at the same three columns. It compares the prefix with the reference, restores Ratty, then compares the completed sequence and cursor reply. These 1,308 splits include partial scalars, regional indicators, emoji tags, skin tones, joiners, Indic conjuncts, and Hangul.

The property and variation selector checks compare 6,812 complete frames. Each mode uses both selectors on 371 variation bases and tests 1,332 property range endpoints alone and after a Latin letter. Another 144 sequences switch DEC 2027 between a base and its continuation, then restore the saved mode and query the cursor. These checks read reference cells from the grid because zero-width attachments can leave a cached render row unchanged.

Run the following commands to regenerate the checked-in properties and vectors. The [generator](tools/graphemes.py) caches its five inputs under `build/ucd` and verifies their pinned SHA-256 digests. Normal tests run offline. See the [Unicode license](UNICODE-LICENSE.txt).

```sh
python3 tools/graphemes.py
rustfmt --edition 2024 vt/src/properties.rs vt/src/breaks.rs
git diff -- vt/src/properties.rs vt/src/breaks.rs
```

To regenerate [the checked-in width table](vt/src/tables.rs), run `python3 tools/unicode_tables.py` using the pinned Unicode 17.0.0 EastAsianWidth.txt data. Check the resulting diff before committing a data update.

## Detailed compatibility and performance

The [paired probes](bench/README.md) compare pending wrap, individual styles, event contents, and intermediate checkpoints. They also measure in-memory throughput and private memory under matched conditions. Run `./check.sh --coverage --reference --strict` with Neovim and the benchmark prerequisites. The strict gate matched 3,371/3,371 cases at three chunk sizes, including full history contents under the configured page policy. This establishes equality for the observed fields and streams at the tested dimensions. 49 harness tests cover saved cursor timing and restoration, progress line redraws, CPU trend validation, paired release budgets, confirmation runs, snapshot mismatches, trace review, REP, regression reports, persistent frame reads, the decoder, exact events, styles, history, resize timing, exclusion of warmups, and memory sampling. Five additional [PTY tests](bench/test_pty.py) cover event framing, deadlines and byte limits, raw slave replies with partial writes, encoded host input, and five interactive Neovim checkpoints. These tests run separately from the strict case count. The LLVM gate above covers the VT library, cursor and pointer model, and replay driver. The benchmark adapters and Python harness have separate smoke tests.

Run `./check.sh --coverage --reference --frames` to add 21 optional tests with Neovim, Pango, and Cairo. The live benchmark waits for a quiet interval after Neovim shows the cursor. The tests cover varying startup bytes, bounded launches, and immediate failure on frame, event, pixel, or timed update differences. Each admitted trial compares the entire startup stream at update zero. A mismatch identifies the release roles, run, update, and SHA-256 digests for each differing layer (PTY input, terminal frame, or rendered pixels). The tests compare incremental painting with a fresh canvas, check color conversion, compare every printable ASCII tile with explicitly colored Pango output, and exercise repeated input through both engines. The tests verify cached decoding against the uncached decoder, including changes in glyph length and viewport width, truncated headers and payloads, and invalid UTF-8. Live trials compare PTY bytes, full frames, and pixels and validate cursor progression. The tests impose no timing thresholds. See [the latency protocol](bench/README.md#interactive-and-frame-latency) for dependencies, statistics, and limits.

## Million-session endurance run

Every scheduled compatibility run includes the million-session comparison. Pushes and pull requests keep the shorter suite. After `./check.sh --strict --fuzz`, run `python3 -B bench/endurance.py --jobs 4` or enable **endurance** when dispatching the public compatibility workflow. The nightly suite still runs its independent 100,000-session check. The endurance run covers indices 0 through 999,999 of generator v1 with seed 7501, including the nightly fixed prefix. Do not add the two counts.

Each worker reuses a pair of probe processes, constructs a fresh terminal and applies the case's history and chunk settings before every session. The [driver](bench/src/driver.rs) reserves the little-endian length 0xfffffffe followed by two u32 values for this operation. The next normal frame confirms the new state. Each worker compares every operation and samples Linux private memory after 100 cases, at 10,000-case intervals, and at the end. The JSON report records half-open index ranges, both probe hashes, and measurements in KiB. Sampling captures allocator retention and the current workload. It cannot prove the absence of leaks.

Use `--cases`, `--seed`, and `--jobs` to reproduce a run. On mismatch inspect `build/fuzz/INDEX/observed.json`. The runner retries the case in isolated processes and uses the existing reducer when it reproduces. Preserve the shard range for failures that depend on prior sessions.

## Persistent PTY, graphics, and scrollback tests

Run `python3 -B bench/soak.py` after building the probes. The [nightly test](bench/soak.py) opens a raw PTY and uses one terminal per engine for 50,000 exchanges. It changes the kernel window size, switches screens, writes numbered Unicode output, checks frames and cursor replies, and sends each reply back through the PTY. The slave is a deterministic test driver. At each memory sample it also restores Ratty from a snapshot and checks the frame.

A second terminal repeatedly displays and deletes 50,000 distinct Kitty images on a retained surface. Every cycle checks the complete painted and cleared surfaces plus all five live usage counters after deletion. The first memory sample follows cycle 100. Later samples occur every 1,000 cycles and at the end. Use `--cycles` for longer trials. These tests measure operation counts, not a fixed wall-clock duration.

The scrollback test sends one million numbered, styled lines with a wide character in 977 batches. It cycles through heights of 8, 32, 12, and 24 rows at 16 columns with a 1,000-row history budget. Both engines retain whole pages, so the observed history length can exceed the requested budget. The test compares the entire viewport and history after every resize and feed, checks cumulative evictions and restores the final Ratty snapshot. It samples private memory after every eight batches and the final partial batch, before restoring. Set `--lines` to change this workload independently of `--cycles`.

Nightly CI archives `soak.json` with all three Ratty private memory series in KiB. Any series exceeding its first sample by more than 1,024 KiB fails the run, even if later samples fall again.

## Portable builds

Follow the [binding guide](BINDINGS.md) to reproduce the three native jobs and the Wasm exchange and browser checks. The [migration test](bench/test_migration.py) separately checks the libghostty-vt probe boundary in strict CI. See the [comparison scope](COMPATIBILITY.md#switching-engines-at-the-probe-boundary).

[Native cross builds](CROSS.md) compile replay on Linux and execute the portable replay suite on Windows and Apple Silicon. The GTK job uses Xvfb to exercise a keyboard controller, a clipboard round trip, live resize, a 256 KiB queued PTY write, a 512-bell input burst, selection and image rendering. See the [hardware check](BINDINGS.md#hardware-texture-check) for independent GPU validation.
