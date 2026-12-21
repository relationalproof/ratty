# Ratty — Rattle TTY

Ratty is an experimental embeddable virtual terminal for Rattle. Its first consumer is the [Duvy prototype](DUVY-HANDOFF.md). The design targets observable behavior from [libghostty-vt](https://lib.ghostty.org/vt/index.html) 1.0.0. The reference engine runs in a separate test process. Ratty can evolve its own Rattle API without duplicating the Ghostty C ABI.

## Development

Use x86-64 Linux, Bazel 9.3.1, and a bootstrapped sibling [Rattle checkout](https://github.com/relationalproof/rattle/tree/5584ef617bb750a2ec46247d2822e75f1314264c). The local override points to `../rattle/rattle`. The first build checks the standard library and may take several minutes.

```sh
../rattle/rattle/build/bazel test //experiments/wrap:unit --test_output=all
```

The [horizontal cursor model](experiments/wrap/src/lib.rt) keeps the cursor inside the row and tracks delayed wrap separately. With autowrap enabled, printing a single-column glyph at the last column sets a flag. A subsequent CUU or EL clears it, even when the cursor cannot move up. SGR preserves it. The next glyph consumes any pending wrap.

AnTT checks both total functions against their contracts. Tests cover the 96-column margin, width one, and the largest u16 width. Preserving the flag on CUU in a temporary copy caused a proof failure with a pending wrap and final byte 65. The proof covers these horizontal transitions. Vertical motion, decoding, Unicode, and external I/O require independent checks. [Rattle is a research preview](https://github.com/relationalproof/rattle#security-considerations). Use trusted local inputs.

## Design and milestones

1. Build a headless library and replay tool. Keep incomplete UTF-8 and control sequences across writes. Return ordered events, including exact DSR replies. Check intermediate frames and chunk independence.
2. Represent graphemes and styles independently. Preserve wide cell pairs across edits. Delegate complete program status reports to the shared OSC 7501 decoder.
3. Integrate with Duvy through a single writer per terminal, dirty rows, input modes, and bounded history. The host owns the PTY and all external effects. Check incremental drawing against full frames.
4. Add resize, reflow, and versioned snapshots. Require equivalent output when saving and resuming at any byte boundary. Measure parsing, frame latency, and memory at equal retention and feature levels before optimizing. Evaluate a C ABI, Wasm, and Kitty graphics independently.

### Historical reference experiments

With the two Duvy probes built in a sibling checkout, run these optional comparisons.

```sh
python3 -B ../duvy/rattle/bench/compare.py --check-only
python3 -B experiments/replay.py
```

Both commands compare Duvy's two engines. The second reports nine focused cases and fails if splitting the same input changes a probe's observable output. See the [handoff](DUVY-HANDOFF.md) for the baseline and its limitations.
