# Ratty compatibility matrix

The reference is **libghostty-vt 1.0.0** on x86-64 Linux. Ratty exposes a native Rattle API and [C ABI 1](ABI.md). The [C adapter](bench/ghost/adapter.c) calls the public reference API with the host settings described in the [benchmark guide](bench/README.md). The comparisons cover terminal behavior and input bytes. They do not imply binary compatibility or exhaustive coverage.

**Matched** means the listed checks agree for the tested examples. **Partial** indicates known gaps or a limited comparison. **Host** marks responsibilities outside the headless library. **Open** marks missing features.

## Measuring coverage

**16381 of 16384 named traces match** across 21 feature rows in the [behavior report](bench/behavior.json). The Traces column counts each trace once under the default restore policy. The [driver](bench/behavior.py) makes 375,546 comparisons. A trace must agree at every checkpoint with feed chunks of 1, 7, and 16,384 bytes.

**16384 of 16384 with Ghostty restore** covers the same inputs. The driver reuses the 10537 traces without a restore and reruns the 5847 persistence traces with the [optional restore rule](SNAPSHOT.md), adding 146,139 comparisons. The three default differences are the active, saved, and hidden primary cursors after a backward tab. Both live engines retain a pending wrap away from the last column. Restoring libghostty-vt 1.0.0 clears that flag. [Migration controls](bench/test_migration.py) check uninterrupted behavior. These results cover the named traces only.

The latest 2,048 traces combine repeated width changes, switching DEC 2027 between Unicode scalars, erasing scrollback after a height cycle, and toggling origin and wrap modes with scrolling margins. Each group runs 256 live traces and the same 256 with a checkpoint.

The v0.40.0 traces test long soft-wrapped lines, Unicode clusters split near the right margin, selection after reflow, and primary-screen reflow behind modes 47 and 1049. Each group includes 256 live traces and 256 with an intervening snapshot. In DEC 2027 legacy mode, attaching a zero-width character can leave the reference render cache stale. The driver reads the reference grid directly for traces that disable this mode and repeats that choice after restoration.

The v0.39.0 traces combine width changes with one-row height changes, scroll regions with border drags, and styled glyph replacement with cursor movement. They compare each operation with and without a snapshot. Additional traces check image placements after changes to the viewport and cell height and compare repeat and release events across keyboard stack changes.

The border drag traces reverse direction after a single row change with a saved cursor and numbered Unicode rows. Editing traces cross glyph boundaries, exercise IND after line and scroll operations above a fixed footer, and repeat those operations across checkpoints. Other traces change image cell metrics and combine Kitty keyboard stack updates with flag edits.

The bulk resize traces number the source rows and check cursor restoration on both sides of the point where history supplies half the viewport. The scroll region traces distinguish scroll up (SU) from delete lines (DL). A full-width SU starting at row zero adds the displaced rows to history even when a bottom margin protects a footer. DL discards those rows. A [separate comparison](bench/test_oracles.py) checks 576 combinations of history budgets, chunk sizes, margins, background colors, and scroll commands, including LF and IND. Additional traces edit wide and combining characters, move images across layers, and switch screens with active Kitty keyboard flags.

The incremental resize traces move one row at a time across the history boundary. The editor traces exercise destructive backspace, clearing a new line, and style changes with pending wrap. They also resume after a partial color command or between a space and the following backspace. Separate traces check Kitty flag changes and repeated mouse motion around redraws.

The saved cursor traces shrink and grow the viewport with the cursor saved on each of eight rows. When the saved row moves above the viewport, restoring the cursor must place it at the upper left and cancel pending wrap. These cases run both with and without a snapshot.

The line-edit traces cover counts of zero, one, two, and nine inside vertical margins. An explicit zero leaves DCH, IL, DL, SU, and SD unchanged, including pending wrap. An omitted count requests one operation. ICH and ECH treat zero as one. Extra nonempty parameters invalidate these single-count commands.

For single-count cursor commands and REP, a trailing separator ends the previous field. An extra value invalidates the command. HPR and VPR distinguish an explicit zero from an omitted count. Zero clears pending wrap without moving the cursor.

These traces sample specific behavior. A full score can coexist with a Partial status. The Live PTY and Sixel rows have separate application and decoder tests. Three other rows describe host responsibilities. None of these five rows contributes to the trace count. See [reproduction and review](bench/README.md#feature-traces).

The [inventory script](bench/inventory.py) reads the installed public headers from the pinned reference build. Its [machine-readable inventory](bench/inventory.json) includes each external function name, every mode name and number, and the observed DECRQM states. The strict job checks the inventory for drift.

- **Mode reports** matched for 43 of 43 mode declarations at 250 checkpoints. Each of four ANSI modes has initial, set, reset, and RIS checkpoints. Each of 39 DEC modes also has save and restore checkpoints. The test compares complete frames and reply bytes after each operation. Code 1 means set and code 2 means reset. Mode 3 stays reset without permission from mode 40. The clipboard test host enables reporting for 5522.
- **Public API use** covers 214 of 214 distinct `GHOSTTY_API` functions across three test files. The native [adapter](bench/ghost/adapter.c) references 208. The [logging check](bench/ghost/log.c) calls one more, verifying the exact stderr bytes for scoped and unscoped messages with explicit lengths. The [WebAssembly test](bench/ghost/wasm.mjs) directly references 15 functions, including all five Wasm-only allocation and handle helpers. Ten overlap with the native adapter. The inventory counts direct call sites, excluding inline helpers and indirect calls. These counts measure test harness use. Individual features can still differ.
- **WebAssembly behavior** is tested separately in the [compatibility workflow](.github/workflows/compatibility.yml). Two independent modules compare 23,760 key events across five Kitty flag settings, all 176 physical keys, nine modifier combinations, and three actions. They also compare both focus reports. The test checks allocation, reuse of an opaque handle slot, clearing on take, and cleanup on the reference module. These event counts are separate from the native input corpus.
- **Behavioral results** use separate denominators for fixed streams, host events, generated sessions, and feature-specific checks. A matching mode report alone cannot establish implementation of all associated behavior.

<details>
<summary>Distinct test references by public header</summary>

| Header under ghostty/vt | Functions referenced | Public functions |
| --- | ---: | ---: |
| allocator.h | 2 | 2 |
| build_info.h | 2 | 2 |
| color.h | 11 | 11 |
| color_scheme.h | 1 | 1 |
| focus.h | 1 | 1 |
| formatter.h | 7 | 7 |
| grid_ref.h | 5 | 5 |
| grid_ref_tracked.h | 5 | 5 |
| key/encoder.h | 5 | 5 |
| key/event.h | 16 | 16 |
| kitty_graphics.h | 17 | 17 |
| modes.h | 1 | 1 |
| mouse/encoder.h | 6 | 6 |
| mouse/event.h | 11 | 11 |
| osc.h | 8 | 8 |
| paste.h | 3 | 3 |
| render.h | 27 | 27 |
| screen.h | 4 | 4 |
| search.h | 10 | 10 |
| selection.h | 19 | 19 |
| sgr.h | 9 | 9 |
| size_report.h | 1 | 1 |
| snapshot.h | 12 | 12 |
| style.h | 2 | 2 |
| sys.h | 2 | 2 |
| terminal.h | 18 | 18 |
| types.h | 2 | 2 |
| unicode.h | 2 | 2 |
| wasm.h | 5 | 5 |

</details>

## Independent parser and report checks

[Oracle tests](bench/test_oracles.py) compare OSC title events and SGR cell colors with the standalone reference parsers. They cover BEL and ST, bounded capture of unknown OSC payloads by the reference parser, and an unknown SGR suffix after bold. Ratty ignores these unknown OSC commands. Additional checks match three Kitty image layers and render-state rectangles against stored placements. One test reverses cursor key mode for a single key encoder and checks that a fresh encoder still uses the terminal mode. Output selection and one rightward adjustment are compared with explicit Ratty ranges. These two examples cover the resulting coordinates only. The reference host also encodes DECRQM and size reports independently of the terminal parser and compares reset behavior with RIS. [Migration tests](bench/test_migration.py) require the streamed, buffered, and allocated reference continuations to agree.

The adapter checks the reference version and compares standalone codepoint and grapheme widths with cursor movement for eight text samples. It parses four palette entries through the config and color APIs, checks the named colors against X11, then compares indexed and RGB SGR cells. These checks use the reference configuration syntax only in the test harness.

The adapter reads OSC, APC, and DCS boundary flags from the reference type metadata and splits Ratty input at each reported stop. The tests also compare historical rows before and after reference compression, verify color scheme reports under mode 2031, and sample Kitty frame pixels at controlled times. Three 256-entry palettes and the X11 catalog supply truecolor SGR inputs to both engines. Independent formulas check the reference luminance, perceived brightness, and contrast values. Name lookup and history compression run on the reference side only.

The split render update test clears all damage, marks alternating rows, and compares the dirty iterator with Ratty’s complete frame. It reads cells in reverse column order, checking width tags and scalar counts after edits and resizes. The snapshot test compares streamed output byte for byte with allocated and fixed-buffer encodings, limits each reader callback to 17 bytes, and checks the decoder offset and continuation setting before resuming input.

## Host input

Both the native Rattle probe and [C ABI 1](bench/abi_input.py) run the following corpus against the public Ghostty encoders. Each comparison must match the same group counts.

| Feature | Status | Traces | Evidence and limits |
| --- | --- | ---: | --- |
| Legacy keyboard | Matched | 9/9 | Physical key identifiers 0 through 175, press, repeat, release, composition, function keys, modifiers, and control characters. Unmapped keys can produce no bytes. |
| VT keyboard modes | Matched | 267/267 | Application cursor (1), application keypad (66 and ESC = / ESC >), backarrow (67), keypad policy (1035), Alt prefix (1036), and modifyOtherKeys level 2. |
| Kitty keyboard | Matched | 1083/1083 | All 32 flag combinations on layout events, selected combinations on every physical key, alternate keys, text, repeat, release, and eight stack slots per screen. |
| Layout and IME | Host | Host | Supply committed UTF-8, unshifted scalar, consumed modifiers, and composition state. Platform keyboard mapping and macOS Option policy are outside the Linux profile. |
| Mouse tracking | Matched | 266/266 | X10 (9), normal (1000), button (1002), and any motion (1003), including same-cell suppression, drags, releases, and wheel buttons. |
| Mouse wire format | Matched | 404/404 | X10, UTF-8 (1005), SGR (1006), URXVT (1015), and SGR pixels (1016). Input uses integer pixels relative to the terminal. The host removes padding. |
| Alternate scroll | Partial | 4/4 | Mode 1007 tells the host when it can translate wheel input to cursor keys. The host chooses the scroll distance. |
| Paste and focus | Matched | 147/147 | Mode 2004 frames paste data. Mode 1004 gates focus reports. The tests compare control replacement, multiline text, embedded terminators, Unicode, and empty input. [88 text paste transactions](bench/test_substitution.py) check conservative and mode-aware confirmation, explicit approval, and actual PTY writes. |
| Clipboard policy | Host | Host | The host reads the clipboard, checks consent, and sends approved bytes. The host approves or rejects each OSC 52 request. Opt-in Kitty packet handling covers read requests, write fragments, commits, and aborts. The host owns grants and transaction storage. |

The [input comparison](bench/input_check.py) sends identical state changes to both terminals before encoding events. The reference adapter reads every key and mouse event back before encoding, including cleared buttons on reused mouse events. A separate [reset check](bench/test_annotations.py) verifies that a duplicate motion becomes reportable again after resetting the encoder. The corpus checks the complete byte sequence, including empty results. The [release counts](bench/input_counts.json) cover **138,120 events**.

| Input group | Compared |
| --- | ---: |
| Legacy physical keys | 30,976 |
| Legacy layout events | 11,520 |
| Kitty flag combinations and layout | 46,080 |
| Kitty physical keys | 15,488 |
| Kitty stack and screen transitions | 27,008 |
| Mouse | 7,020 |
| Paste | 20 |
| Focus | 8 |

## Terminal output and host integration

| Feature | Status | Traces | Evidence and limits |
| --- | --- | ---: | --- |
| Grid, cursor, editing, and SGR | Matched | 2462/2462 | The [strict report](bench/compatibility.json) covers individual color channels, style flags, underline types, wraps, pending wrap, visibility, and ordered events. REP retains the last printed base scalar across cursor movement, erasure, and screen switches. |
| Screen switching | Matched | 520/520 | 47 retains alternate content, 1047 clears it on exit, 1048 saves or restores the cursor, and 1049 clears on entry and restores the cursor on exit. Changes to autowrap remain active across screen changes. |
| Resize and history | Matched | 2186/2186 | [Geometry tests](bench/geometry.py) cover reflow, clipping, pixel metrics, partial writes, saved cursors, and sampled x86-64 page boundaries up to 512 columns. [144 additional configurations](bench/test_bench.py) cover background-only rows and right-edge clipping at two chunk sizes. |
| Unicode | Partial | 609/609 | Unicode 17.0 segmentation passes 766 boundary vectors. [Width checks](TESTING.md#unicode-conformance) cover all 1,112,064 Unicode scalar values, 6,812 property and selector frames, 4,596 on-screen segmentation cases, 1,308 restored UTF-8 splits, and 144 mode transitions. The terminal applies its own display policy, including mode 2027 and a 128-byte per-cell limit. |
| Device and mode reports | Partial | 41/41 | DA, DSR, DECRQM, DECRQSS, window sizes, synchronized output, and a subset of XTGETTCAP. Tracking a mode for queries does not guarantee its complete rendering behavior. |
| ANSI and DEC transitions | Partial | 355/355 | Insert and newline modes, custom tabs, reverse wrap, visibility reports, and DEC private save and restore. 208 horizontal margin cases cover DECSLRM, DECOM, editing, scrolling, and width changes. Six more check column switching and reverse-video reports. Actual color inversion belongs to the renderer. |
| OSC 8 and OSC 133 | Matched | 263/263 | [Grid reference checks](bench/test_annotations.py) compare URI bytes, cell roles, and cursor prompt state after editing and screen output. Shell-specific options and hyperlink activation belong to the host. |
| OSC 52 | Matched | 7/7 | 60 combinations of selectors, read and write payloads, and BEL or ST. Tests use in-memory callbacks and compare decoded data and replies. Requests are limited to a 4,096-byte OSC payload. |
| Text extraction and selection | Partial | 373/373 | 2,048 selection geometry checks cover drag order, containment, normalized endpoints, and equality. Another 12 plain-text formatter comparisons using fixed buffers, allocated buffers, and streaming writers cover linear ranges, rectangles, reverse selections, soft wraps, and wide cells. Line and select-all endpoints are compared on every cell of ten screens, including blank rows and retained history. [Tracked endpoint tests](bench/test_annotations.py) compare both live and snapshot coordinates after scrolling, narrowing, widening, and retargeting. Word tests cover default delimiters, directional lookup, wide tails, and soft wraps. Native tests also cover edits and restore. The annotation checks also compare default styles, wrapping, and continuations between visible rows. Gesture interpretation belongs to the host. |
| Search | Partial | 207/207 | 60 queries compare counts and bidirectional navigation with scrolling disabled. Each step checks the selected index and both endpoints, including wraparound. Cases cover history, overlapping hits, ASCII case, non-ASCII text, soft wraps, and hard line breaks. Ratty supports synchronous and incremental oldest-first searches. The host scrolls to the result. |
| Control strings | Partial | 265/265 | The suite checks title, working directory, progress, and OSC 7501. The strict event stream omits raw prompt marker payloads. SOS and PM payloads remain opaque. |
| Live PTY | Matched | Separate | [Raw slave and editor](bench/test_pty.py) and [interactive TUI tests](bench/test_tui.py) exercise Bash Readline, fzf, Neovim, less, and less inside tmux. The pager comparison excludes the tmux status line. |
| Display, fonts, and processes | Host | Host | [Offscreen tests](bench/test_latency.py) use the same simplified CPU renderer for both engines. |
| Session persistence | Partial | 5844/5847 | [Versions 1 through 6](SNAPSHOT.md) store Ratty state, including built-in graphics and persistent Sixel colors. Tests compare both native restores and uninterrupted controls. Ghostty snapshot interchange is unsupported. |
| OSC 5522 | Partial | 6/6 | [60 transaction comparisons](bench/test_annotations.py) cover two terminators and three input chunk sizes. [Native tests](vt/src/tests.rs) cover MIME lists, aliases, paste grants, and atomic writes. Consent, grant lifetime, and OS access belong to the host. |
| Kitty graphics | Partial | 1063/1063 | [118 fixed and 64 generated sessions](bench/test_graphics.py) compare replies, pixels, and placement rectangles, including relative chains. [Animation tests](bench/test_oracles.py) compare displayed images and the next update delay at 7,608 checkpoints across 336 scenarios. A separate [placement test](bench/test_oracles.py) compares automatic IDs and named collisions across 51 sessions at 222 restored checkpoints. Another 60 checkpoints cover direct commands split at the terminator and relative placements during migration. A further 192 metric transition cases compare stored offsets, cell spans, cursor motion, and pixel extents at 768 restored checkpoints. The adapter also checks aggregate geometry against the separate pixel, grid, source rectangle, and viewport queries. Ratty full and incremental surfaces match an independent CPU composition of reference data at [1,023 checkpoints](bench/graphics.json). Host GPU behavior is outside the comparison. |
| Sixel | Partial | Separate | [99 images](bench/sixel.json) match libsixel 1.10.5 on 23,304 pixels. Native tests cover palette persistence and vertical scaling. The Sixel reference is independent of libghostty-vt. [Device-specific limits](GRAPHICS.md#protocol-support) apply. |

## Reproduce and diagnose

Follow the [prerequisites](TESTING.md#reference-comparisons), then run the same local command as the [compatibility job](.github/workflows/compatibility.yml).

```sh
./check.sh --reference --strict --fuzz
python3 -B bench/fuzz.py --seed 7501 --cases 100000
python3 -B bench/fuzz.py --interactive --seed 20261222 --cases 10000
```

The fixed suite contains 3,371 cases. Routine fuzzing covers 8,192 VT sessions and 1,024 interactive sessions. The nightly command covers indices 0 through 99,999 for seed 7501, including the first 4,096 cases from that seed in routine CI. The scheduled [endurance run](TESTING.md#million-session-endurance-run) repeats that prefix on persistent probes and extends it through index 999,999. A separate nightly command uses the UTC date as its seed for 10,000 interactive sessions. The example pins a specific date. Event counts, fixed cases, and sessions measure different things. Keep their totals separate.

For input differences, the log shows the group, mode setup, hex event, actual bytes, and expected bytes. Rerun `python3 -B bench/input_check.py` to repeat the same sequence, including prior pointer positions. Generated VT failures have [automatic reduction and replay](TESTING.md#deterministic-differential-fuzzing).

## Switching engines at the probe boundary

The [resume experiment](bench/test_migration.py) runs seven streams through Ratty, libghostty-vt with continuation tracking, and an uninterrupted libghostty-vt control. Both test engines serialize and replace their own terminal twice per stream. Every step compares the raw frame and ordered event bytes against the control. The streams cover split UTF-8, CSI, OSC, the alternate screen, cursor visibility, history, and pending wrap. Each continues with a bell, cursor reports, and resize. All 14 restore points and 42 stream steps match.

This supports replacing the engine behind the tested probe operations. Each adapter still owns the engine-specific handles, event mapping, and snapshot format. Applications cannot load Ghostty snapshots into Ratty or link Ratty in place of the Ghostty C library.

The [ABI substitution test](bench/test_substitution.py) also switches the host between the Python binding and Ghostty's public C adapter at all 83 byte boundaries of six streams. It verifies that allocated and caller-owned continuation buffers agree, compares both snapshot encoders, and drains Ghostty's incremental decoder through the last history page. After restoration it compares 332 terminal steps and 664 keyboard and mouse calls. The host checks visible and historical cell text and style, wraps, cursor, active screen, and PTY writes. Other event tags remain outside this test.
