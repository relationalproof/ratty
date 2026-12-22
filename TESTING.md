# Verification and test coverage

## Native Rattle

After the [quick start](README.md#quick-start), run `./check.sh` to check the native library, build the replay consumer, and run the following tests. Ratty uses the Rattle compiler's Rust dialect for the VT and replay sources, with plain Rattle for the cursor model. The native build keeps proof checks enabled.

| Suite | Checks |
| --- | --- |
| [Cursor model](experiments/wrap/src/lib.rt) | Three tests cover the right margin, width one, and the largest u16 width. |
| [VT library](vt/src/tests.rs) | Fifty-one tests exercise compact cell visits, wide runs and their split points, cursor origin, line editing, paged eviction, device and mode queries, output events, input boundaries, erasure, screen switching, Unicode, scrollback, invalid data, and queue pressure. A deterministic test inspects 8,000 intermediate edits at widths one through eight and compares final state and event order with byte-at-a-time input. Another test checks wide pairs, cursor bounds, history, and row lengths after 2,000 interleaved resizes and edits. |
| [Replay integration](tests/replay.py) | Six tests cover the public consumer, invalid arguments, Linux I/O errors, binary output, chunk sizes, and OSC 7501. They replay 139 terminal-facing fixtures from two initial states, including the whitespace query. Six reply-direction fixtures belong to the program side. |

The two total cursor functions have explicit postconditions. Given a valid column and a pending flag only at the right margin, `print_one` specifies the next column, delayed wrap, and whether to wrap before drawing. `after_csi` models CUU, EL, and SGR. During development, changing CUU and EL to preserve pending wrap made AnTT reject the postcondition for final byte 65 with pending wrap enabled. The scalar path checks the preconditions at runtime. Bulk ASCII and wide-pair paths have separate tests, including byte-by-byte comparisons with expanded rows. The proof does not extend to all VT transitions, parser compatibility, Unicode, or I/O.

## Reference comparisons

Run `./check.sh --reference` with access to the private Duvy checkout and its local experiments. These optional comparison tests run separately from public CI. The [adapter](tests/reference.py) imports its fixture reader from `../duvy/rattle/bench/compare.py` and runs `../duvy/target/release/examples/vtprobe`. If necessary, build the reference from the Duvy checkout with Rust, Cargo, and Zig 0.17.x.

```sh
(cd ../duvy && cargo build --locked -p duvy-vt --release --example vtprobe)
```

The December 21, 2026 run matched all **36 Duvy cases** and **9 focused cases** at 96 by 26 cells against Duvy's libghostty-vt 1.0.0 probe. The test fails on any observed difference. It also compares Ratty's own binary dump across normal and one-byte reads. These checks cover the final grid, visible cell colors, presence of extra styling, cursor position and visibility, history length, last status code, and reply byte count. The adapter normalizes invisible foreground colors and collapses style flags to match the reference format. It cannot establish full compatibility, intermediate frame equality, or exact reply contents. The native tests check individual styles and exact DSR replies separately.

The probe's internal `--dump` format starts with seven decimal fields separated by spaces and terminated by LF. They give x, y, cursor visibility, pending wrap, history length, status, and total reply bytes. Each row-major cell follows with little-endian foreground u32, background u32, flags u16, UTF-8 byte count u32, and text. Colors use indices 0 through 255, 256 for default, and `0x01RRGGBB` for RGB. The dump omits underline type and color, soft wrap, and cell kind. It is unsuitable for restoring sessions.

The older `python3 -B experiments/replay.py` compares two Duvy probes independently of Ratty. Its findings are documented in [the handoff](DUVY-HANDOFF.md).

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

| Metric | Required | Measured on December 21, 2026 |
| --- | ---: | ---: |
| Lines | 99% | 99.72% |
| Functions | 100% | 100% |
| Regions | 97% | 99.54% |

LLVM instruments the shared VT and replay sources plus a line-preserving copy of the cursor model with proof annotations removed. It excludes the OSC dependency, test code, and toolchain. This measures the Rust compatibility build. Rattle machine code, AnTT proofs, and branch coverage have no LLVM percentage here.

## Unicode conformance

The native tests run all 766 cases from [GraphemeBreakTest.txt](https://www.unicode.org/Public/17.0.0/ucd/auxiliary/GraphemeBreakTest.txt) against the streaming API. Each scalar has an expected boundary flag under [UAX #29 revision 47](https://www.unicode.org/reports/tr29/tr29-47.html). The test resets state between cases. Separate terminal tests check split UTF-8, emoji presentation, Hangul, regional indicators, Indic conjuncts, and the 128-byte cell limit. Control handling, isolated marks, unsupported variation selectors, and display widths follow terminal policy.

Run the following commands to regenerate the checked-in properties and vectors. The [generator](tools/graphemes.py) caches its five inputs under `build/ucd` and verifies their pinned SHA-256 digests. Normal tests run offline. See the [Unicode license](UNICODE-LICENSE.txt).

```sh
python3 tools/graphemes.py
rustfmt --edition 2024 vt/src/lib.rs
git diff -- vt/src/properties.rs vt/src/breaks.rs
```

To regenerate [the checked-in width table](vt/src/tables.rs), run `python3 tools/unicode_tables.py` with Python's Unicode 16.0.0 database. Check the resulting diff before committing a data update.

## Detailed compatibility and performance

The [paired probes](bench/README.md) compare pending wrap, individual styles, event contents, and intermediate checkpoints. They also measure in-memory throughput and private memory under matched conditions. Run `./check.sh --coverage --reference --strict` with Neovim and the benchmark prerequisites. The strict gate matched 1,472/1,472 cases at three chunk sizes, including full history contents under the configured page policy. This establishes equality for the observed fields and streams at the tested dimensions. Nine harness tests cover persistent frame reads, the decoder, exact events, styles, history, resize timing, exclusion of warmups, and memory sampling. Four additional [PTY tests](bench/test_pty.py) cover event framing, deadlines and byte limits, raw slave replies with partial writes, and five interactive Neovim checkpoints. These tests run separately from the strict case count. The LLVM gate above covers the VT library, cursor model, and replay driver. The benchmark adapters and Python harness have separate smoke tests.

Run `./check.sh --coverage --reference --frames` to add three optional tests with Neovim, Pango, and Cairo. They compare incremental painting with a fresh canvas, check color conversion, and exercise repeated input through both engines. The tests verify cached decoding against the uncached decoder, including a truncated frame. Live trials compare PTY bytes, full frames, and pixels and validate cursor progression. The tests impose no timing thresholds. See [the latency protocol](bench/README.md#interactive-and-frame-latency) for dependencies, statistics, and limits.
