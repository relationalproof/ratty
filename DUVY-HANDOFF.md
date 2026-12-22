# Duvy integration and acceptance criteria

Duvy is a prospective consumer of Ratty. Paths beginning with `../duvy` refer to a separate private checkout. These requirements describe the intended integration. Ratty owns its releases, API, and tests. See the [README](README.md) for current support.

## First integration

- Ship a public Rattle library for one terminal. Ratty owns the parser, grid, modes, history, input encoding, and typed events. Duvy owns PTYs, processes, scheduling, focus, agents, notifications, and windows. Tests and benchmarks must run without a display or PTY.
- Accept dimensions and a history budget at construction. Expose input consumption, events, viewport, cursor, history, dirty rows, and a plain text snapshot for agents. Any split inside UTF-8, CSI parameters, or the two bytes of ST must preserve the result.
- Cover CR, LF, BS, HT, delayed wrap, cursor addressing and save/restore, erasure, insertion, deletion, DECSTBM, primary and alternate screens, indexed and RGB colors, and common SGR flags. Distinguish blanks, wide heads, tails, and margin padding. Plan for combining marks, ZWJ, skin tones, and Indic text. Keep ordinary cells small and store unusual styles and strings separately.
- Emit ordered PTY replies, titles, working directories, bells, OSC 133, OSC 9;4, OSC 7501, and synchronized output changes. Only the daemon with the live PTY may send replies. A mirror must never duplicate them. Limit resources and keep rejected sequences off the screen.
- Call the sibling [OSC 7501 decoder](https://github.com/RattleNative/rattle-osc7501/tree/v0.9.0) once per complete body with its terminator and the direction to the terminal. Preserve IDs, kinds, progress, app names, titles, messages, clear scope, and queries. Opaque DCS, APC, SOS, and PM payloads cannot issue reports. Duvy owns the per-pane store, prompt and exit handling, timestamps, read state, and notifications. A reset clears state without withdrawing replies already produced in the same input batch.

## Before switching the production backend

1. Validate resize and soft-wrap reflow in the host. Preserve the cursor and viewport, bound history in lines and bytes, and page through it. Measure idle compression with many background panes. Duvy typically keeps about 10,000 lines.
2. Version and bound snapshots. Include modes, tab stops, both buffers, cursor, history, and partial parser state. Test saving at every byte boundary and comparing the resumed state and events with uninterrupted execution. Load the viewport before older history. Duvy owns conversion or fallback for existing Ghostty snapshots.
3. Check key, mouse, and paste bytes, including bracketed paste, application cursor mode, and Kitty keyboard support. Test selection, hyperlinks, DSR, and DA. Replay shells, Neovim, and agents.
4. Integrate the headless driver. Duvy can adapt its measurement format. Ghostty C ABI compatibility is optional. See VT (`../duvy/src/vt.rs`), input (`../duvy/src/input.rs`), status (`../duvy/src/status.rs`), session protocol (`../duvy/docs/SESSION-PROTOCOL.md`), and bindings (`../duvy/crates/vt`).

## Duvy measurements on December 20, 2026

These are historical results from Duvy's own prototype. Run the following in the sibling Duvy Rattle checkout with Rattle, Rust, Zig 0.17, and the OSC 7501 checkout available.

```sh
./duvy compare --check-only
./duvy compare --cpu 6 --mib 16 --runs 7 --data ../../ghostty-bench-data
python3 bench/editor.py
```

The comparison script (`../duvy/rattle/bench/compare.py`) checks 32 focused examples and four Duvy recordings with whole and single-byte writes. It compares final cell text, foreground and background, presence of extra styling, cursor, history length, status, and reply length. Intermediate frames, modes, individual style flags, and reply contents need separate tests. The reference probe (`../duvy/crates/vt/examples/vtprobe.rs`) uses libghostty-vt 1.0.0. See the Rattle probe (`../duvy/rattle/src/probe.rt`) for the other side.

The baseline (`../duvy/rattle/bench/vt-baseline.json`) used a Ryzen AI Max+ 395, CPU 6, 96 by 26 cells, 16 KiB chunks, about 16 MiB per workload, one warmup, and seven timed runs. Medians exclude construction, rendering, IPC, and UI work. Ghostty evicted pages under a scaled byte budget. Duvy used a fixed 1,000-line cap. They retained different amounts of history.

| Workload | Duvy Rattle (MiB/s) | Ghostty (MiB/s) |
| --- | ---: | ---: |
| Short lines | 224.0 | 160.5 |
| ASCII | 4483.4 | 2629.6 |
| Logs | 1164.7 | 1636.9 |
| CJK | 296.3 | 334.7 |
| Progress redraw | 383.2 | 381.8 |

Before row recycling and 16-byte ASCII SIMD, short lines reached 27.5 MiB/s and ASCII reached 205.2 MiB/s. Incomplete styling makes SGR rates misleading. With 64 panes, each receiving 600 varied 80-character lines and retaining 575 history rows, private memory increased by about 266 KiB per Duvy pane and 485 KiB per Ghostty pane. Ghostty full compression reduced this to 237 KiB, or 133 KiB with repeated text. Report active and idle usage separately.

Editing and margin fixes raised agreement from 18 to 26 of 36. Neovim 0.12.6 still differed during opening, editing, and scrolling. After OSC integration (`../duvy/rattle/bench/with-osc7501.json`), 27 of 36 matched. Final status agreement rose from 87 to 137 of 137 non-probe inputs, including all 54 discard cases. This comparison omits full event metadata. See integration notes (`../duvy/rattle/bench/OSC7501.md`), state handling (`../duvy/rattle/src/status.rt`), and PTY tests (`../duvy/rattle/test.py`).

The [focused replays](experiments/replay.py) confirmed agreement for an invalid ID. CUU and EL at the right margin, combining marks, ZWJ, DSR, and alternate screen cursor placement still differed. Preserve the intentional feature detection difference for a question mark surrounded by spaces. The shared fixtures accept it and Ghostty ignores it.
