# Native Rattle cross builds

The [cross-build workflow](.github/workflows/cross.yml) uses [RattleNative at e01c31e3f](https://github.com/RattleNative/rattle/tree/e01c31e3fdd44ddc5c328dc224b1fcaa61c07918) to compile the real [replay CLI](replay/src/main.rs) on x86-64 Linux. Both executables include Ratty's VT core, Rattle zip, and the pinned OSC dependency. These experimental executables use Rattle throughout. The [ABI 1 libraries](ABI.md) and [JavaScript module](BINDINGS.md) still use rustc.

| Host | Output | Code generator |
| --- | --- | --- |
| Windows x86-64 | `ratty-replay.exe` | Rattle baseline objects and the Windows PE32+ linker |
| Apple Silicon | `ratty-replay-macos-arm64` | Rattle MIR and the AArch64 Mach-O backend |

## Reproduce on Linux

Start with an empty parent directory, the [native prerequisites](README.md#quick-start), Rustup, and a C toolchain. Run these commands from Ratty.

```sh
./tools/bootstrap.sh
rustup toolchain install nightly-2026-08-15 --profile minimal
./tools/cross.sh
```

If a separate RattleNative checkout already contains the pinned commit, set `RATTLE_NATIVE_SOURCE=/path/to/rattle` to reuse its Git objects. The default is `../rattle`. The script exports a clean archive into a temporary tree. If the commit is absent, it fetches only the pinned revision in `build/cross/upstream`. Sibling source files and build directories remain untouched. Set `ANTT_BIN` to reuse a matching AnTT executable from the pinned checkout. Otherwise Cargo builds the locked checker with the upstream Rust toolchain.

The script generates the ABI assembly tables using AnTT, builds the two host compilers from source, and collects the [transitive MIR and object files](replay/cross.bzl) with Bazel. It rebuilds all Windows objects with the same stage-one compiler so the linker's version checks apply to every input. The Apple Silicon backend emits an ad hoc signature. The macOS job verifies it before execution.

## Run on the destination

Copy the target executable and `parse.json` from `build/cross` into the same directory of a Ratty source checkout on the destination. On macOS, restore execute permission after extracting a CI artifact.

```sh
chmod +x build/cross/ratty-replay-macos-arm64
export RATTY_REPLAY=build/cross/ratty-replay-macos-arm64
export RATTY_OSC_FIXTURES=build/cross/parse.json
printf 'hello\r\nworld' | "$RATTY_REPLAY" 8 2
python3 -B tests/replay.py -v
```

On Windows use PowerShell with Python 3.11 or later.

```powershell
$env:PYTHONUTF8 = "1"
$env:RATTY_REPLAY = "build/cross/ratty-replay.exe"
$env:RATTY_OSC_FIXTURES = "build/cross/parse.json"
python -B tests/replay.py -v
```

The destination jobs run fourteen replay tests covering exit codes, plain text, styled binary dumps, byte splits, snapshot restoration, partial Kitty and Sixel transfers, reflow and resize reports, malformed input, deterministic chunking, and OSC records. Only the Linux-specific directory and `/dev/full` error test is skipped.

## Trust and portability limits

The stage-one compiler can emit baseline objects and MIR but cannot run a verdict. The cross-build requests these intermediate files without Bazel proof validation and uses the bootstrap link mode. The independent Linux workflow still checks Ratty's contracts, typing, and verdict. That verdict does not certify the two new backends.

The pinned AArch64 baseline cannot lower the dynamic trait table used by the standard panic hook. The unmodified runtime fails to compile at `TablePointer(29)` in `std::rt::panic`. For Darwin MIR only, the script replaces one exact report call in a temporary copy of the standard library. It writes the panic text and any available source location directly to stderr and keeps the existing abort. The build stops if the expected hook changes. Custom panic callbacks are unavailable on this path. Replay registers none. This change never enters the Linux or Windows runtime.
