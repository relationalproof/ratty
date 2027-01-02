# Native Rattle cross builds

The [cross-build workflow](.github/workflows/cross.yml) uses [RattleNative at e63b872a8](https://github.com/RattleNative/rattle/tree/e63b872a87f055343b360f2e84e20b7d76402f64) to compile the [replay CLI](replay/src/main.rs) and [measurement probe](bench/src/main.rs) on x86-64 Linux. The executables include Ratty's VT core, Rattle zip, and the pinned OSC dependency. These experimental executables use Rattle throughout. The portable [ABI 1 libraries](ABI.md) and [JavaScript module](BINDINGS.md) use rustc. The separate [hosted Rattle library](ABI.md#hosted-rattle-on-linux-x86-64) builds all 23 ABI 1 exports on Linux x86-64 with the native workflow’s compiler pin.

| Host | Output | Code generator |
| --- | --- | --- |
| Windows x86-64 | `ratty-replay.exe`, `ratty-probe.exe`, `ratty-check.exe` | Rattle baseline objects and the Windows PE32+ linker |
| Apple Silicon | `ratty-replay-macos-arm64`, `ratty-probe-macos-arm64`, `ratty-check-macos-arm64` | Rattle MIR and the AArch64 Mach-O backend |

The [standalone ABI checks](abi/cross.rs) compile the [same implementation](abi/lib.rs) into each target executable. They call all 23 entry points and verify structure sizes, history cells, snapshot handoff, input bytes, and RGBA damage. The cross linker produces a standalone executable without a proof verdict. Calls originate inside that executable, so these checks cannot verify the external C calling convention or dynamic loading. The [portable build](BINDINGS.md) tests those separately using a C consumer. Hosted Rattle shared libraries remain Linux x86-64 only. The pinned driver rejects Windows hosted images, and its Windows DLL option links an executable that imports a DLL. Apple Silicon uses a separate Mach-O executable generator.

## Reproduce on Linux

Start with an empty parent directory, the [native prerequisites](README.md#quick-start), Rustup with a Linux x86-64 toolchain, Clang with the integrated assembler, GNU objcopy with x86-64 COFF support, GNU patch, and a C toolchain. Run these commands from Ratty.

```sh
./tools/bootstrap.sh
rustup toolchain install nightly-2026-08-15 --profile minimal
./tools/cross.sh
```

If a separate RattleNative checkout already contains the pinned commit, set `RATTLE_NATIVE_SOURCE=/path/to/rattle` to reuse its Git objects. The default is `../rattle`. The script exports a clean archive into a temporary tree. If the commit is absent, it fetches only the pinned revision in `build/cross/upstream`. Sibling source files and build directories remain untouched. Set `ANTT_BIN` to reuse a matching AnTT executable from the pinned checkout. Otherwise Cargo builds the locked checker with the upstream Rust toolchain.

The script uses the upstream bootstrap helper to generate the ABI assembly tables, logic hashes, and compiler source hash. It builds the two host compilers from source, and collects the [transitive MIR and object files](replay/cross.bzl) with Bazel. It rebuilds all Windows objects with the same stage-one compiler so the linker's version checks apply to every input. The Apple Silicon backend emits an ad hoc signature. The macOS job verifies it before execution.

## Run on the destination

Copy the target executables and `parse.json` from `build/cross` into the same directory of a Ratty source checkout on the destination. On macOS, restore execute permission after extracting a CI artifact.

```sh
chmod +x build/cross/ratty-*-macos-arm64
build/cross/ratty-check-macos-arm64
export RATTY_REPLAY=build/cross/ratty-replay-macos-arm64
export RATTY_OSC_FIXTURES=build/cross/parse.json
printf 'hello\r\nworld' | "$RATTY_REPLAY" 8 2
python3 -B tests/replay.py -v
```

On Windows use PowerShell with Python 3.11 or later.

```powershell
$env:PYTHONUTF8 = "1"
build/cross/ratty-check.exe
$env:RATTY_REPLAY = "build/cross/ratty-replay.exe"
$env:RATTY_OSC_FIXTURES = "build/cross/parse.json"
python -B tests/replay.py -v
```

The destination jobs run fourteen replay tests covering exit codes, plain text, styled binary dumps, byte splits, snapshot restoration, partial Kitty and Sixel transfers, reflow and resize reports, malformed input, deterministic chunking, and OSC records. Only the Linux-specific directory and `/dev/full` error test is skipped.

## Exchange snapshots

Use a Linux x86-64 checkout built with `./check.sh` as the sender. The [exchange driver](tests/exchange.py) generates 90 byte splits and seven additional cases for retained history, OSC status, multi-packet Kitty, compressed RGB, a custom Sixel palette, an animation after one completed loop, and a gap in automatic placement IDs. Another 12 cases check automatic parent bindings and named collisions on both screens at three byte splits for each replacement and deletion. Three more grow a hidden primary screen with retained history in modes 47, 1047, and 1049, then restore it on the sender. Three Kitty cases transfer natural, single-axis and explicit cell sizes before any pixel metrics are available. Three transfers start at 130 rows, resize to 63, 64, or 129 rows and split a colon-delimited underline color across hosts. Three transfers exercise ASCII history eviction, split REP commands, and interrupted DCS queries. Two additional transfers displace the REP register before a split command. All 123 cases check the replay envelope and cover snapshot versions 1 through 6.

```sh
python3 -B tests/exchange.py send build/exchange
```

Copy the `.start` files from that directory to `build/exchange` on the destination. Set `RATTY_REPLAY` as above and use the same source revision. Run the following command with `python` on Windows or `python3` on macOS.

```sh
python3 -B tests/exchange.py reply build/exchange
```

The workflow also sets `RATTY_LIBRARY` to the absolute path of the target hybrid library and adds `--abi` to the reply command. This runs the same resize and input through both the native executable and the shared library, checks every byte including reply counts, and returns the library result to Linux. Use the same option to check a local ABI 1 build.

The receiver requires a byte-for-byte match with its own encoding before restoring the Linux snapshot. It resizes the terminal and continues each session. Copy only the generated `.reply` files back to a separate directory per destination on Linux. Use the Linux replay binary to check the returned snapshots, consume the final bytes, and compare the resulting snapshots and dumps with a control that skips the return checkpoint.

```sh
python3 -B tests/exchange.py check build/from-windows
python3 -B tests/exchange.py check build/from-macos
```

Use only the synthetic test fixtures from the same run. Real recordings may contain private terminal data.

## Retry a missing macOS runner

Run `python3 -B tools/retry_macos.py RUN_ID` with an authenticated GitHub CLI to inspect a failed Native cross builds or Portable builds run. The [helper](tools/retry_macos.py) checks the job conclusions and the hosted runner acquisition error. A queue delay notice alone is insufficient. Add `--retry` to request one rerun of the failed jobs. Verify the final status and returned snapshots on the same commit before publishing. Run `python3 -B tools/test_retry_macos.py` for the offline checks.

## Trust and portability limits

The stage-one compiler can emit baseline objects and MIR but cannot run a verdict. The cross-build requests these intermediate files without Bazel proof validation and uses the bootstrap link mode. The independent Linux workflow still checks Ratty's contracts, typing, and verdict. That verdict does not certify the two new backends.

The AArch64 backend in this revision supports dynamic trait tables. Darwin uses the original standard library MIR, including the standard panic hook. The executable builds use the unmodified backend. Only the layout export driver uses the extension described below.

## Hybrid ABI 1 libraries

The experimental hybrid packages expose the same 23 [ABI 1 symbols](abi/v1.symbols) as the portable libraries. The [Rust declarations](experiments/layout/hybrid.rs) route 290 VT operations to the Rattle object in the same library. These operations handle history limits, transfers and cache capacity, resize and reflow, cursor movement and retention, margin checks, CSI parameter counts, OSC 133 markers, status reports, mode defaults, keyboard mappings, mouse reporting, selection bounds, PNG and Sixel decoding checks, Kitty transfers, image placement, animation, pointer coordinates, wide cells and erase boundaries, circular scrolling, image budgets, placement IDs and parent choice, cell offsets and cropping, animation frames, clock restarts, loop budgets, elapsed time and delays, damage masks, damage limits, SGR colors, command validation, snapshot framing and validation, Unicode scalar validation, Hangul indexing, REP sources, and event capacity. Only cursor clamping has no direct VT caller. Rustc compiles the remaining VT and host code. Applications need only the selected ABI library at runtime.

After the [Linux cross build](#reproduce-on-linux), use Rust 1.99.1, C and C++ compilers, and zlib development headers. Install MinGW-w64 and LLVM for the Windows steps.

```sh
export RUSTUP_TOOLCHAIN=1.99.1 RATTY_ABI_BACKEND=hybrid
rustup toolchain install "$RUSTUP_TOOLCHAIN" --profile minimal --target x86_64-pc-windows-gnu
./abi/check.sh
./abi/package.sh
./abi/windows.sh
```

For Apple Silicon, copy the Linux job's `cross-replay` artifact into `build/cross` in a checkout at the same commit. It includes `ratty_layout.macos.o` and the matching license files. On the Mac, run the following commands.

```sh
./tools/bootstrap.sh --coverage-only
export RUSTUP_TOOLCHAIN=1.99.1 RATTY_ABI_BACKEND=hybrid
rustup toolchain install "$RUSTUP_TOOLCHAIN" --profile minimal
./abi/check.sh
./abi/package.sh
```

Each build verifies the 290 external references in the VT archive before linking and checks the public symbols of the resulting library. The [workflow](.github/workflows/cross.yml) runs the VT unit suite, C consumers, and Python input comparison on the destination hosts. Windows runs the executables in `build/windows-hybrid` beside the extracted DLL. Linux and macOS use `build/abi-hybrid`. The final linked images have no AnTT verdict. Keep the standalone layout library for testing its separate experimental C interface.

## Experimental layout libraries

The same build produces `libratty_layout.so` for Linux x86-64, `ratty_layout.dll` and `ratty_layout.lib` for Windows x86-64, and `libratty_layout.dylib` for Apple Silicon. Use the [C header](experiments/layout/ratty_layout.h) with the matching library. The release archive `ratty-layout-experimental.tar.gz` contains all three targets. The 291 functions have no terminal handles, allocator, or dependencies on the ABI 1 library.

| Export | Result |
| --- | --- |
| `ratty_layout_clamp_cursor` | A zero-based column bounded by the new width |
| `ratty_layout_reflow_span` | The smaller of the remaining and free cell counts |
| `ratty_layout_resize_row` | An absolute row mapped to the new viewport |
| `ratty_layout_image_budget` | Unused image bytes, saturating at zero |
| `ratty_layout_clipped_span` | Length remaining inside an extent from the requested start |
| `ratty_layout_history_limit` | Effective history capacity, including the first page |
| `ratty_layout_height_pull` | Number of rows brought into view when the viewport grows |
| `ratty_layout_height_boundary` | Rows preceding a shrunken viewport before page eviction |
| `ratty_layout_spare_slots` | Cache slots left after accounting for history and existing spare rows |
| `ratty_layout_reflow_advance` | Source position after a run, capped at the row end |
| `ratty_layout_damage_span` | Visible row count in a damage word |
| `ratty_layout_placement_end` | Pixel extent including the cell offset, capped at the unsigned limit |
| `ratty_layout_reflow_top` | First visible row before eviction |
| `ratty_layout_reflow_skip` | Retained rows before the first relevant wrap flag |
| `ratty_layout_damage_shift` | Right shift for an inclusive damage mask |
| `ratty_layout_snapshot_supported` | Nonzero version within the reader ceiling |
| `ratty_layout_snapshot_fits` | Room for a length-prefixed byte string |
| `ratty_layout_history_fits` | Combined history and viewport budget |
| `ratty_layout_pool_reuse` | Rows available for height growth |
| `ratty_layout_reflow_capacity` | Initial reflow reservation |
| `ratty_layout_reflow_floor` | Minimum reflow extent including the cursor |
| `ratty_layout_snapshot_limit` | Storage ceiling in bytes |
| `ratty_layout_snapshot_margins` | Inclusive vertical scroll region |
| `ratty_layout_snapshot_frame` | Current frame and animation length |
| `ratty_layout_queue_fits` | Event headroom for a resize |
| `ratty_layout_repeat_source` | One-based source for the legacy REP register |
| `ratty_layout_restore_wrap` | Pending wrap at the right edge on reference restore |
| `ratty_layout_triple_scalar` | Canonical three-byte UTF-8 scalar |
| `ratty_layout_hangul_index` | One-based precomposed Hangul syllable index or zero |
| `ratty_layout_repeat_scalar` | Non-control Unicode scalar eligible for REP |
| `ratty_layout_snapshot_field` | Length-prefixed field within the remaining bytes and size limit |
| `ratty_layout_snapshot_footer` | Space for the snapshot checksum |
| `ratty_layout_snapshot_columns` | Valid horizontal margins for the restored width |
| `ratty_layout_snapshot_style` | Style flag and underline limits |
| `ratty_layout_reflow_free` | Remaining columns in the destination row |
| `ratty_layout_reflow_inline` | Space for a complete hard line at the left edge |
| `ratty_layout_reflow_target` | One-based cursor extent with trailing rows |
| `ratty_layout_legacy_mouse` | Legacy mouse coordinate limits |
| `ratty_layout_mouse_offset` | UTF-8 mouse wire offset |
| `ratty_layout_mouse_button` | Button code before modifier bits or 255 for an unsupported button |
| `ratty_layout_frame_insert` | Requested frame or append index |
| `ratty_layout_frame_delete` | Clamped frame deletion index |
| `ratty_layout_frame_inside` | Extent within the remaining canvas |
| `ratty_layout_frame_overlap` | Overlap of equal-length half-open spans |
| `ratty_layout_frame_gap` | Nonnegative animation delay |
| `ratty_layout_next_nonzero` | Successor that skips the reserved zero ID |
| `ratty_layout_automatic_start` | First candidate for an anonymous image ID |
| `ratty_layout_image_lines` | Bounded line feeds after placement |
| `ratty_layout_frame_storage` | Frame count and byte budget check |
| `ratty_layout_selection_columns` | Selection endpoint column validation |
| `ratty_layout_selection_step` | One step toward the final selection index |
| `ratty_layout_playback_state` | Valid animation playback state |
| `ratty_layout_keyboard_mask` | Kitty keyboard flag range |
| `ratty_layout_physical_ascii` | Base ASCII digit or letter for a physical key |
| `ratty_layout_keypad_digit` | Numeric keypad digit |
| `ratty_layout_kitty_number` | Kitty function and keypad private-use codes |
| `ratty_layout_control_digit` | Control mappings for digits three through seven |
| `ratty_layout_kitty_alternate` | Eligibility for alternate key reporting |
| `ratty_layout_tracking_mode` | Stored mouse tracking identifier |
| `ratty_layout_mouse_format` | Stored mouse encoding identifier |
| `ratty_layout_cursor_shape` | Stored cursor shape |
| `ratty_layout_snapshot_body` | Frame length excluding the checksum or zero for a short header |
| `ratty_layout_image_limit` | Restored graphics memory limit |
| `ratty_layout_report_axis` | One-based cursor position relative to the origin |
| `ratty_layout_move_up` | Upward movement across the top margin |
| `ratty_layout_move_forward` | Forward movement clipped to an inclusive edge |
| `ratty_layout_origin_position` | One-based addressing with zero treated as one |
| `ratty_layout_left_step` | Horizontal movement before reverse wrapping |
| `ratty_layout_margin_pair` | Ordered margin arguments within the active dimension |
| `ratty_layout_inside_margin` | Inclusive margin membership |
| `ratty_layout_edit_end` | Exclusive endpoint of an edit |
| `ratty_layout_down_limit` | Downward movement boundary |
| `ratty_layout_bitmap_shape` | Bitmap axis bounds |
| `ratty_layout_bitmap_budget` | RGBA allocation budget |
| `ratty_layout_raw_channels` | Raw RGB or RGBA channel count |
| `ratty_layout_cell_metric` | Cell pixel dimension |
| `ratty_layout_crop_offset` | Clipped source origin |
| `ratty_layout_png_chunk` | PNG chunk envelope |
| `ratty_layout_png_methods` | PNG compression, filter, and interlace methods |
| `ratty_layout_png_palette` | PNG palette eligibility and length bounds |
| `ratty_layout_png_pass` | Remaining extent for a PNG pass |
| `ratty_layout_png_components` | PNG component count or zero for an invalid format |
| `ratty_layout_png_alpha` | PNG transparency payload length |
| `ratty_layout_sixel_color` | Sixel hue or red channel bounds |
| `ratty_layout_sixel_values` | Sixel percentage bounds |
| `ratty_layout_sixel_repeat` | Sixel repeat count |
| `ratty_layout_sixel_aspect` | Sixel vertical pixel aspect |
| `ratty_layout_sixel_run` | Sixel horizontal and work limits |
| `ratty_layout_sixel_dots` | Sixel six-bit dot mask or invalid sentinel |
| `ratty_layout_kitty_format` | Kitty transfer format |
| `ratty_layout_image_eviction` | Image eviction decision |
| `ratty_layout_transfer_slice` | External image byte range |
| `ratty_layout_command_key` | ASCII command field name |
| `ratty_layout_signed_key` | Signed Kitty fields |
| `ratty_layout_literal_key` | Single-byte Kitty command values |
| `ratty_layout_bank_images` | Restored image count |
| `ratty_layout_bank_placements` | Live and restored placement count |
| `ratty_layout_automatic_parent` | Implicit parent placement selection |
| `ratty_layout_parent_key` | Restored parent identity |
| `ratty_layout_compact_cell` | Compact cell kind and scalar pairing |
| `ratty_layout_padding_column` | Padding at the right edge |
| `ratty_layout_semantic_anchor` | Restored prompt anchor |
| `ratty_layout_dedicated_mode` | Private mode with dedicated state |
| `ratty_layout_sgr_group` | SGR attributes accepting subparameters |
| `ratty_layout_underline_variant` | Underline fallback |
| `ratty_layout_indexed_color` | Indexed color byte range |
| `ratty_layout_rgb_color` | RGB channel ranges |
| `ratty_layout_ansi_palette` | ANSI palette index or invalid sentinel |
| `ratty_layout_transfer_budget` | Staged Kitty transfer size |
| `ratty_layout_transfer_kind` | Kitty image or frame transfer |
| `ratty_layout_animation_action` | Kitty frame and animation actions |
| `ratty_layout_image_ids` | Exclusive image identifier and number |
| `ratty_layout_keypad_suffix` | SS3 digit suffix or zero outside the keypad |
| `ratty_layout_function_suffix` | SS3 suffix for F1 through F4 or zero |
| `ratty_layout_simple_key` | Unmodified Backspace, Enter, or Tab byte |
| `ratty_layout_control_null` | Control combinations that encode NUL |
| `ratty_layout_control_delete` | Control combinations that encode DEL |
| `ratty_layout_control_letter` | Lowercase control letters excluding Tab and Enter aliases |
| `ratty_layout_kitty_operator` | Kitty keypad operator or zero |
| `ratty_layout_kitty_modifier` | Kitty left and right modifier numbers or zero |
| `ratty_layout_mouse_sgr` | Mouse protocols with distinct release suffixes |
| `ratty_layout_x10_button` | Buttons available in X10 tracking |
| `ratty_layout_pixel_divisor` | Nonzero cell size for pointer division |
| `ratty_layout_paste_newline` | Unbracketed line breaks requiring paste confirmation |
| `ratty_layout_zero_edit` | Edit commands that preserve the screen for an explicit zero |
| `ratty_layout_clipboard_selector` | OSC 52 selector length including an empty default |
| `ratty_layout_clipboard_packet` | OSC 5522 packet space after the prefix |
| `ratty_layout_mime_length` | Nonempty MIME type length |
| `ratty_layout_grant_length` | Clipboard grant length |
| `ratty_layout_clipboard_slot` | Room for another clipboard entry or alias |
| `ratty_layout_clipboard_limit` | Bound the decoded clipboard budget to 64 MiB |
| `ratty_layout_listing_space` | Clipboard listing space including two separator bytes |
| `ratty_layout_ansi_mode` | Mutable ANSI modes |
| `ratty_layout_fixed_reset` | ANSI modes permanently reset in DECRQM |
| `ratty_layout_private_default` | Enabled DEC modes when no saved value exists |
| `ratty_layout_tracking_selector` | DEC modes that select mouse tracking |
| `ratty_layout_format_selector` | DEC modes that select a mouse encoding |
| `ratty_layout_single_count` | Single-count CSI commands other than zero-preserving edits |
| `ratty_layout_pair_command` | CSI cursor and margin commands with two optional parameters |
| `ratty_layout_relative_zero` | Relative cursor commands that honor explicit zero |
| `ratty_layout_pair_parameters` | Allow a final separator after the second CSI field |
| `ratty_layout_snapshot_base` | Base versions allowed in a version 6 snapshot |
| `ratty_layout_primary_digit` | Decimal first byte in a primary device attributes request |
| `ratty_layout_control_unit` | Control combinations that encode the unit separator |
| `ratty_layout_control_literal` | Control digits that retain their ASCII value |
| `ratty_layout_control_mask` | Control punctuation mapped by the low five bits |
| `ratty_layout_pad_byte` | Numeric keypad operator byte or zero |
| `ratty_layout_pad_suffix` | Application keypad operator suffix or zero |
| `ratty_layout_cursor_suffix` | Cursor key suffix or zero |
| `ratty_layout_tilde_number` | Tilde parameter for navigation, Help, Menu, or F3 |
| `ratty_layout_kitty_system` | Kitty system key code or zero |
| `ratty_layout_kitty_navigation` | Kitty keypad navigation code or zero |
| `ratty_layout_kitty_lock` | Lock keys treated as modifiers in Kitty reports |
| `ratty_layout_legacy_byte` | Legacy Backspace, Enter, Escape, or Tab byte |
| `ratty_layout_punctuation_key` | Base punctuation for physical keys or zero |
| `ratty_layout_backspace_mods` | Modifier sets eligible for DEC backarrow mode |
| `ratty_layout_kitty_unshifted` | Keys requiring the unshifted character in Kitty reports |
| `ratty_layout_prompt_break` | OSC 133 markers that start a fresh line away from column zero |
| `ratty_layout_prompt_start` | OSC 133 prompt markers |
| `ratty_layout_prompt_input` | OSC 133 input markers |
| `ratty_layout_prompt_output` | OSC 133 output markers |
| `ratty_layout_sgr_set` | Style bits enabled by independent SGR attributes |
| `ratty_layout_sgr_clear` | Style bits cleared by independent SGR resets |
| `ratty_layout_sgr_foreground` | Basic and bright foreground parameters |
| `ratty_layout_sgr_background` | Basic and bright background parameters |
| `ratty_layout_sgr_extended` | Extended foreground, background, and underline colors |
| `ratty_layout_palette_offset` | Status report offset from the ANSI color base or eight for indexed color |
| `ratty_layout_indexed_fields` | Complete semicolon-delimited indexed color fields |
| `ratty_layout_rgb_fields` | Complete semicolon-delimited RGB color fields |
| `ratty_layout_hex_digit` | Uppercase hexadecimal digit or zero outside the nibble range |
| `ratty_layout_status_length` | Maximum length of an unrecognized status string request |
| `ratty_layout_sixel_parameter` | Sixel parameter bound |
| `ratty_layout_sixel_row` | Sixel row offset bound after advancing six rows |
| `ratty_layout_sixel_opaque` | Sixel background modes that fill untouched pixels |
| `ratty_layout_named_image` | Kitty image addressed by ID or number |
| `ratty_layout_kitty_reply` | Kitty reply allowed by the quiet level and success flag |
| `ratty_layout_reply_frame` | Include the frame number in a Kitty frame reply |
| `ratty_layout_raw_dimensions` | Required dimensions for raw Kitty pixels |
| `ratty_layout_inflated_length` | Nonempty decompression target up to 64 MiB |
| `ratty_layout_raw_frame` | Clip raw animation frames to the declared pixel length |
| `ratty_layout_bitmap_action` | Kitty actions that decode a complete bitmap |
| `ratty_layout_image_range` | Inclusive Kitty image deletion range |
| `ratty_layout_height_growth` | Full viewport growth supplied by history |
| `ratty_layout_height_shrink` | Full viewport shrink without history eviction |
| `ratty_layout_bottom_anchor` | Cursor on the final physical row |
| `ratty_layout_margin_end` | Default lower or right margin when omitted or zero |
| `ratty_layout_mode_state` | DECRQM status of a mutable mode |
| `ratty_layout_vertical_up` | CUU and CPL move toward the upper margin |
| `ratty_layout_vertical_down` | CUD, CNL, and VPR move down |
| `ratty_layout_absolute_row` | Absolute row addressing with optional column |
| `ratty_layout_edit_cells` | Insert, delete, and erase characters |
| `ratty_layout_edit_lines` | Insert and delete lines inside margins |
| `ratty_layout_erase_request` | ED and EL requests with ordinary erase parameters |
| `ratty_layout_paste_space` | Paste controls replaced with a space |
| `ratty_layout_mouse_index` | Clamp a pixel quotient to the cell index domain |
| `ratty_layout_legacy_function` | Legacy SS3 function keys except modified F3 |
| `ratty_layout_shift_scalar` | Shift-only character eligible for modifyOtherKeys |
| `ratty_layout_kitty_numeric` | Kitty numeric keypad and extended function key ranges |
| `ratty_layout_kitty_function` | Kitty function keys with a nonnumeric suffix |
| `ratty_layout_physical_alnum` | Physical digit and letter key ranges |
| `ratty_layout_base64_padding` | Base64 padding permitted by the encoded length modulo four |
| `ratty_layout_alias_length` | Maximum byte length of a clipboard MIME alias |
| `ratty_layout_delete_named` | Kitty deletion by image ID or number |
| `ratty_layout_delete_position` | Kitty deletion by row, column, point, or point and z index |
| `ratty_layout_placement_matches` | Zero placement ID selects every placement of the image |
| `ratty_layout_delete_last_frame` | Deleting the last frame also removes the image with selector F |
| `ratty_layout_replace_by_id` | Start an image replacement by ID without an image number |
| `ratty_layout_one_more_row` | Single-row change between adjacent viewport heights |
| `ratty_layout_full_region` | Vertical scroll region spanning the entire screen |
| `ratty_layout_whole_row` | Erase interval covering all columns |
| `ratty_layout_horizontal_forward` | CUF and HPR advance the cursor horizontally |
| `ratty_layout_absolute_column` | CHA and HPA address an absolute column |
| `ratty_layout_tab_command` | Forward and backward tab commands |
| `ratty_layout_mode_burst` | Commands that can generate a batch of mode reports |
| `ratty_layout_dcs_interruption` | CAN, SUB, and ESC end a pending DCS request |
| `ratty_layout_alternate_mode` | DEC modes that switch screen buffers |
| `ratty_layout_cursor_escape` | DECSC or DECRC selected by mode 1048 |
| `ratty_layout_capability_length` | Nonempty hexadecimal names of up to eight bytes |
| `ratty_layout_osc_terminator` | BEL and ESC terminate an OSC payload |
| `ratty_layout_simple_physical` | Physical Backspace, Enter, and Tab keys |
| `ratty_layout_system_physical` | Physical lock, print, and pause keys |
| `ratty_layout_operator_physical` | Physical keypad operator and separator keys |
| `ratty_layout_navigation_physical` | Physical keypad navigation keys |
| `ratty_layout_modifier_physical` | Left and right Alt, Control, Meta, and Shift keys |
| `ratty_layout_frame_number` | One-based source or destination frame number |
| `ratty_layout_compose_extent` | Zero composition extent selects the full image dimension |
| `ratty_layout_animation_running` | Multiple frames in a playback state other than stopped |
| `ratty_layout_implicit_placement` | Nonempty Kitty command without an explicit placement ID |
| `ratty_layout_parent_cycle` | Named ancestor that would create a placement cycle |
| `ratty_layout_delete_layer` | Only point deletion with selector q requires a matching layer |
| `ratty_layout_external_medium` | External media on image transfers and capability queries |
| `ratty_layout_recheck_pins` | Reconcile existing pins after a completed command without placement growth |
| `ratty_layout_bulk_growth` | Expansion with at least half the viewport drawn from history |
| `ratty_layout_scroll_count` | Rows scrolled above a fixed footer |
| `ratty_layout_anchors_fit` | Both cursor columns fit after resizing |
| `ratty_layout_reusable_rows` | Trimmed rows that fit in the spare pool |
| `ratty_layout_stack_depth` | Keyboard stack includes a base entry and fits its capacity |
| `ratty_layout_numeric_suffix` | Numeric Kitty key terminators |
| `ratty_layout_source_area` | Source rectangle has nonzero area |
| `ratty_layout_clipped_anchor` | Saved row lies above the visible origin |
| `ratty_layout_steady_column` | An ordinary in-bounds column needs no horizontal adjustment |
| `ratty_layout_trim_outside` | Crop a hard line before testing whether the removed row is blank |
| `ratty_layout_complete_height` | An in-place width change needs every physical row through the last one |
| `ratty_layout_spare_reset` | Only a trimmed compact row without styles can skip the blank reset |
| `ratty_layout_vertical_zoom` | Repeated source rows are possible only when expanding vertically |
| `ratty_layout_first_deadline` | Choose the earliest deadline among visible animations |
| `ratty_layout_event_suffix` | Numeric Kitty reports add an event suffix for repeats and releases |
| `ratty_layout_empty_modifier` | Text needs an empty modifier field when the default modifier was omitted |
| `ratty_layout_height_ceiling` | Cap the remaining row budget at the largest representable height |
| `ratty_layout_tight_row` | A recycled row must have no excess backing storage |
| `ratty_layout_reconcile_spares` | Reconcile a spare pool when rows were trimmed or spares remain |
| `ratty_layout_retain_history` | Only a positive history budget can retain displaced viewport rows |
| `ratty_layout_loop_setting` | Preserve an omitted loop limit and decode explicit one-based counts |
| `ratty_layout_removable_frame` | Deleting an animation frame must leave at least one frame |
| `ratty_layout_shifted_alternate` | Report a shifted character only if it differs from the primary code |
| `ratty_layout_modifier_field` | Include the modifier field for events and nondefault modifiers |
| `ratty_layout_source_rows` | Count source rows before narrowing, including retained trailing blanks |
| `ratty_layout_saved_blank` | Clip a saved blank to the remaining destination columns |
| `ratty_layout_reflow_offset` | Start a new destination row after a deferred wrap |
| `ratty_layout_pin_in_blanks` | Distinguish a saved position past the content from a saved glyph |
| `ratty_layout_legacy_spacing` | Print spacing scalars separately in legacy width mode |
| `ratty_layout_cell_append` | Bound the encoded text of a cluster without overflowing the sum |
| `ratty_layout_text_selector` | Shrink a wide glyph when a text presentation selector joins it |
| `ratty_layout_edit_fits` | Require a complete edit to fit before the next wrap |
| `ratty_layout_growth_origin` | Locate the history suffix needed for viewport growth |
| `ratty_layout_shrink_count` | Count rows transferred out of a shrinking viewport |
| `ratty_layout_direct_wrap` | Require a pending wrap to be on the right edge before a direct transfer |
| `ratty_layout_compact_spare` | Identify a trimmed row that can be reused without clearing styles or expanded cells |
| `ratty_layout_reflow_height` | Use the new height before narrowing and the old height before widening |
| `ratty_layout_retained_line` | Check whether a hard line fits the new width without wrapping |
| `ratty_layout_unchanged_layers` | Recognize a fully matched layer list with no replacement suffix |
| `ratty_layout_paired_layer` | Require matching suffix lengths and an in-bounds layer index |
| `ratty_layout_trim_floor` | Minimum rows to keep before scrolling, including the cursor row |
| `ratty_layout_report_cell` | One-based pointer coordinate capped at the axis length |
| `ratty_layout_wide_tail` | Adjacent tail column or zero if the pair does not fit |
| `ratty_layout_advance_origin` | Next circular row or zero at the end |
| `ratty_layout_source_span` | Requested source length capped at the available pixels, with zero selecting all remaining pixels |
| `ratty_layout_next_frame` | Next frame index, wrapping or holding at the end |
| `ratty_layout_erase_start` | First column to erase, including the owner of a wide tail |
| `ratty_layout_erase_end` | Exclusive end of the erase range, including a wide tail when it fits |
| `ratty_layout_reflow_extent` | Shortest prefix retaining content and both active and saved cursors |
| `ratty_layout_complete_loop` | Completed loop count after a wrap, capped at the largest u32 |
| `ratty_layout_loops_exhausted` | Whether a nonzero loop limit has been reached |
| `ratty_layout_frame_elapsed` | Elapsed milliseconds after a tick, capped at the largest u32 |
| `ratty_layout_placement_offset` | Pixel offset inside a cell, or zero for an empty cell |
| `ratty_layout_next_placement` | Next automatic ID after unsigned 32-bit rollover |
| `ratty_layout_placement_rank` | A 64-bit ordering key that places explicit IDs before automatic IDs |
| `ratty_layout_select_frame` | Zero-based index after a one-based frame request, preserving the index on invalid input |
| `ratty_layout_restart_clock` | True when stopped playback enters loading or playing |
| `ratty_layout_frame_delay` | Remaining time before a frame change, saturating at zero |
| `ratty_layout_can_append_damage` | Whether fewer than 64 regions have accumulated |

The first five functions return zero for a zero dimension or empty span. For `height_pull`, pass a pointer to an aligned, writable 64-bit unsigned history count, a growth amount, and a one-byte bottom flag. With a nonzero flag the function removes up to the growth amount from the counter and returns the number removed. A null pointer returns zero. Compile the [C consumer](experiments/layout/smoke.c) on Linux after building from source.

```sh
cc experiments/layout/smoke.c -Lbuild/cross -lratty_layout -o build/layout-smoke
LD_LIBRARY_PATH=build/cross build/layout-smoke
python3 -B experiments/layout/test.py
```

The [Rattle export driver](experiments/layout/export.rt) reads the same `wrap.rto` and `wrap.rtm` used by replay. On x86-64 it resolves the stack guard to a local trap and rejects other relocations. The [AArch64 extension](experiments/layout/leaf.patch) runs only in the temporary compiler tree after replay and probe compilation. It returns one function after local branch resolution and rejects additional functions or external relocations. The [assembly bridge](experiments/layout/bridge.S) adapts the integer calling conventions and checks the nonempty grid preconditions. Clang assembles the bridge and Rust's bundled LLD links each library. The [linker stub](experiments/layout/libSystem.tbd) names the system library provided by macOS.

The Linux cross build also runs the C consumer against the Windows bridge object. GNU objcopy converts the COFF container to ELF, and Clang calls the exported functions with the Microsoft x64 calling convention. The placement cycle and row trimming tests vary the fourth argument independently to check the transfer from R9 to RCX. The Windows job still loads the actual DLL and runs the full hybrid suite.

Run the [loader checks](experiments/layout/test.py) from the checkout with the target library in `build/cross`. Use `python` on Windows. Each host compares 2,383,873 calls against independent calculations, including a null pointer, neighboring guard words, empty dimensions, and unsigned limits. The Windows and macOS jobs also compile and run the C consumer. This experiment is restricted to the 291 pinned leaf functions. A compiler change requires a new review of registers, stack usage, and relocations. The Linux AnTT verdict covers source contracts only. These libraries have no stable ABI or unwind support.

## Native input comparison

Both backends also compile the [measurement probe](bench/src/main.rs). Run the following commands after building the [reference](bench/README.md#reproduce-the-comparison) on Linux.

```sh
python3 -B bench/cross_input.py
python3 -B bench/cross_input.py --probe bazel-bin/bench/ratty_probe
```

On the destination, set `--probe` to the path of `ratty-probe.exe` or `ratty-probe-macos-arm64`. Restore execute permission and check the ad hoc signature of the macOS probe first.

The [runner](bench/cross_input.py) batches 138,120 inputs into 99 sessions to avoid platform-specific pipe polling. Each session digest covers the exact requests, setup frames, and length-prefixed responses. Only timings are omitted. A second SHA-256 digest covers the length-prefixed encoded inputs alone. Set `RATTY_LIBRARY` to the full path of the ABI 1 library and run `python3 -B bench/cross_input.py --abi` to compare those same inputs through the Python binding. The [fixtures](bench/input_reference.json) cover physical keys, keyboard layouts, Kitty flags and stack operations, mouse modes, paste, and focus. Strict Linux checks recompute every digest using libghostty-vt 1.0.0 alongside the direct event comparison. Regenerate with `python3 -B bench/cross_input.py --record` after reviewing any reference or corpus change.
