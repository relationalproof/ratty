# Embedding Ratty from C and C++

Ratty v0.34.0 supports ABI 1 on x86-64 Linux, ARM64 Linux, and Apple Silicon macOS, with a preview for Windows x86-64. See the [bindings and release files](BINDINGS.md). The [header](abi/ratty.h) and [export list](abi/v1.symbols) define a separate Ratty interface. Applications using Ghostty handles must adapt their calls. The native Rattle library remains available as `//vt:ratty_vt`.

## Build and link

Use a fresh checkout with Bash, Git, a C/C++ toolchain, platform linker tools, Rust 1.99.1, and zlib development files. The host build needs only the pinned OSC sibling. It compiles the shared VT sources with rustc, removes proof annotations from the model and uses the [system zlib adapter](tools/zip.rs). The [native build](README.md#quick-start) checks the proofs and uses Rattle zip.

```sh
./tools/bootstrap.sh --coverage-only
./abi/check.sh
cc -std=c11 -Ibuild/abi abi/example.c -Lbuild/abi -lratty \
  -Wl,-rpath,'$ORIGIN/abi' -o build/example
build/example
```

The [example](abi/example.c) prints two lines. The Linux release archive contains the tested Ubuntu 24.04 library, header, example and licenses together. To use that directory, extract it and run the following commands from inside it.

```sh
ln -sf libratty.so.1 libratty.so
cc -I. example.c -L. -lratty -Wl,-rpath,'$ORIGIN' -o example
./example
```

On macOS, run the same bootstrap and ABI checks. When building the example from the extracted macOS archive use the following commands.

```sh
ln -sf libratty.1.dylib libratty.dylib
cc -I. example.c -L. -lratty -Wl,-rpath,@loader_path -o example
./example
```

## Hosted Rattle on Linux x86-64

To compile all 23 C exports with Rattle, follow the [native prerequisites](README.md#quick-start). Use GNU binutils with the BFD linker. The binding tests also require Rust, Python, and Go.

```sh
./tools/bootstrap.sh
./check.sh
export RATTY_ABI_BACKEND=rattle
./abi/check.sh
./bindings/check.sh
export RATTY_LIBRARY="$PWD/build/abi-rattle/libratty.so.1"
python3 -B tests/abi_checkpoints.py --seed 7501 --cases 5000
./abi/package.sh
```

The [Bazel target](abi/BUILD.bazel) joins a shared image to the same [ABI implementation](abi/lib.rs) and VT sources as the portable build. Load only the joined `//abi:libratty.so.1` or the copy in `build/abi-rattle`. It uses Rattle's allocator and zip library. The package is `build/ratty-abi1-rattle-linux-x86_64.tar.gz`. Unset `RATTY_ABI_BACKEND` and `RATTY_LIBRARY` to return to the default rustc build.

Choose one implementation per process. The Linux variants share the ABI 1 SONAME. The Rattle library stays loaded for the lifetime of the process so foreign thread destructors can release runtime state. Never transfer a handle or borrowed pointer between library instances. Use a snapshot for that handoff. Calls must return on the entering thread and cannot run from a signal handler. The [upstream hosted linker](https://github.com/relationalproof/rattle/blob/5584ef617bb750a2ec46247d2822e75f1314264c/rattle/compiler/backend/abi/ffi/README.md) issues no verdict for joined libraries. The native VT tests and proof checks run separately. This backend is experimental.

## Hybrid layout preview

The [hybrid builds](CROSS.md#hybrid-abi-1-libraries) embed 225 Rattle layout operations in the rustc ABI 1 implementation on Linux x86-64, Windows x86-64, and Apple Silicon. Use the existing header and link commands for the target platform. The layout symbols stay private. Each archive includes the matching Rattle notices. Choose one variant per process and keep its handles local to that library.

## Windows x86-64 preview

The [Windows build](abi/windows.sh) cross-compiles the same VT sources on Linux with rustc, MinGW-w64, and the locked Rust inflater used by WebAssembly. It preserves panic unwinding for the ABI error boundary. The [RattleNative executables](CROSS.md) use a separate toolchain. The pinned Rattle linker produces executables and can import foreign functions. The [experimental layout DLL](CROSS.md#experimental-layout-libraries) exports 28 operations and has no terminal handles.

After `./tools/bootstrap.sh --coverage-only`, install `gcc-mingw-w64-x86-64` and `llvm` on Ubuntu. Use the same Rust version as above.

```sh
rustup target add x86_64-pc-windows-gnu
./abi/windows.sh
```

Extract `build/ratty-abi1-windows-x86_64.tar.gz` on Windows. To compile the example with MinGW-w64 and load the DLL beside the executable, run these commands in PowerShell.

```powershell
gcc -std=c11 -I. example.c -L. -lratty -o example.exe
.\example.exe
$env:RATTY_LIBRARY = (Resolve-Path .\ratty.dll).Path
```

This preview covers C and Python on Windows x86-64. Use the matching header and import library. The DLL uses the same ABI 1 layouts and 23 exported names as the Unix libraries.

## Compatibility contract

- Check `ratty_abi_version() == RATTY_ABI_VERSION`. ABI 1 preserves existing symbol signatures, struct sizes and field offsets, status values, event tags, and buffer lifetimes. New functions can be added. Incompatible changes require a new ABI and SONAME. The Linux dynamic loader resolves `libratty.so.1`.
- For native source callers, the supported core is `Terminal::new`, `feed`, `resize`, `dimensions`, `cursor`, `plain_text`, `take_events`, `snapshot`, and `restore`. Patch releases preserve these signatures. Other APIs and native layouts remain experimental. Minor releases document migration steps in the README.
- Snapshot formats evolve independently. Use `ratty_v1_reader_version` at the destination and pass that maximum to `ratty_v1_snapshot` at the source. [Migration](SNAPSHOT.md#migrating-between-releases) preserves the complete queue and parser state. Only load trusted Ratty snapshots. The [C tests](abi/test.c) read v1, v2, and v3 fixtures generated by v0.7.0, compare the saved bytes, and finish a split UTF-8 character. A version 4 fixture also checks a finite animation after one completed loop. A version 5 fixture checks a surviving automatic placement after an earlier placement was deleted. A version 6 fixture resumes a split REP after cursor movement and checks that the following snapshot can return to version 1. The reader reports 6.

## Ownership and errors

Serialize calls to one handle. Each successful constructor writes a new owning pointer. Call `ratty_v1_free` exactly once per handle. Passing NULL to free is safe. Restoring creates a separate handle and leaves the source untouched. Never pass a stale or foreign pointer. Supply aligned, writable output objects and readable input arrays of the declared length. Buffers must be disjoint from each other and from handle storage. A zero-length input may use NULL.

Every returned `RattyBytes`, including cell text, is borrowed until the next call on that handle or its destruction. Copy it before retaining it or using it as input on that handle. Use the length, including for embedded zeros. Do not free or modify returned bytes. Constructors, reads and mutations return a signed 32-bit status. Outputs are written only on success.

| Status | Meaning |
| --- | --- |
| RATTY_OK | Operation completed. Feed may have consumed a prefix. |
| RATTY_INVALID | Missing argument, invalid value, malformed text, or invalid snapshot. |
| RATTY_VERSION | The snapshot requires a different reader. |
| RATTY_LIMIT | The snapshot, image budget, or surface exceeds the limit. |
| RATTY_RESIZE_REJECTED | Invalid dimensions, excessive grid size or insufficient event capacity. Drain pending events before retrying valid dimensions. |
| RATTY_PANIC | An internal panic was caught. Free any affected handle. Process aborts and allocation failures cannot be recovered through this status. |

## PTY loop and event records

Feed a byte slice, advance by the consumed count, then drain `ratty_v1_events`. Retry any remaining suffix even after a zero count. The ordered queue can hold 256 events. Drain after a resize as well. Only the live PTY owner should write tag 6 payloads to the process. Handle partial PTY writes outside Ratty. A reset leaves preceding records in the batch intact.

A drain returns concatenated records with no count or padding. Each record begins with a one-byte tag. Each field called a blob has a little-endian u32 length followed by that many bytes. A terminator byte is 0 for BEL and 1 for ST. Stop at the end of the returned slice. Reject unknown tags and truncated records.

| Tag | Event | Payload after tag |
| ---: | --- | --- |
| 0, 1 | Bell, reset | Empty |
| 2, 3, 4, 5 | Title, progress, prompt, working directory | One UTF-8 blob |
| 6 | PTY write | One binary blob |
| 7 | Synchronized output | One byte, 0 or 1 |
| 8 | OSC 7501 program status | One encoded OSC blob |
| 9 | Clipboard read | Target blob and terminator byte |
| 10 | Clipboard write | Target blob and content blob |
| 11 | Kitty clipboard | Packet blob and terminator byte |
| 12, 13 | Kitty graphics, Sixel | One packet blob |
| 14 | Graphics overflow | Empty |

Some host-specific records can arrive through restored sessions. The host decides which external requests to permit. No clipboard or filesystem operations are performed by the ABI.

## Display and input

- `state` reports zero-based cursor coordinates, grid size, screen and key modes, required snapshot reader and image accounting. `text` returns UTF-8 physical viewport rows joined with LF and trimmed on the right. `dirty_rows` drains little-endian u16 indices. Track cursor changes separately.
- `cell` accepts a column and a signed row. Negative rows count back from the newest history row. Cell reads preserve compact rows. A compact scalar uses four bytes of handle-owned scratch storage. Colors are palette indices 0 through 255, 256 for default, or 0x01RRGGBB for RGB. Style flags use [Style](vt/src/style.rs) bits 0 through 8. The underline field uses SGR 4 values 0 through 5. Cell kind values are in the header.
- Pass 0 or 1 for booleans. Use [physical key numbers](vt/src/keys.rs) 0 through 175. Key actions 0, 1, and 2 are release, press, and repeat. Supply the unshifted Unicode scalar or 0 for none, committed UTF-8 text, and the consumed modifier mask. Modifier bits 0 through 5 denote Shift, Ctrl, Alt, Super, Caps Lock, and Num Lock.
- Mouse actions 0, 1, and 2 are press, release, and motion. Button 0 means none. Buttons 1 through 11 follow the [input API](vt/src/input.rs). Report signed pixel coordinates and cell metrics through resize. The handle tracks one pointer and resets motion suppression on output or resize.
- Use `paste_check` to decide whether to request confirmation before `paste`. Focus, paste, keyboard and mouse functions return bytes for the host to send to the PTY. An empty result means no write.
- Enable the built-in image engine with a nonzero `image_limit` up to 64 MiB per screen. Reconfiguration clears stored images. `tick` advances playback in milliseconds. `paint` returns the complete transparent, straight-alpha RGBA8 layer with all z levels and no text. See [graphics limits](GRAPHICS.md#limits-and-verification).

## Incremental texture updates

ABI 1 in v0.9.0 adds `ratty_v1_repaint` and `ratty_v1_drop_surface`. Existing callers keep their signatures and layouts. Applications that link these new functions need a v0.9.0 or later library.

Pass positive pixel dimensions and an inclusive z range. The first repaint and each dimension change return full damage. Later calls report up to 64 dirty regions. Zero regions means the existing texture is current. The handle retains one surface up to 64 MiB. Drop it after losing the GPU texture or to free the cache without removing images. A restored terminal starts with no surface.

Both arrays in `RattyFrame` are borrowed until the next call on the handle. Rectangles use a top-left origin. For each row of a rectangle, copy `width * 4` bytes starting at `pixels.data + (y + row) * stride + x * 4`. Stride is in bytes. Composite the straight-alpha image layer separately from text. See the [WebGL example](bindings/js/demo.html) for partial texture uploads.
