# Saving and resuming Ratty sessions

A snapshot captures one Ratty terminal between API calls. A host can pause at any consumed byte boundary, including inside UTF-8, CSI, OSC, or DCS. Save the unread suffix separately if `feed` returned a short count. Use a single writer while recording the image and input offset.

Starting with v0.23.0, natural-size Kitty placements wait for cell dimensions before painting. The snapshot retains the image and its position. Supply cell dimensions on both hosts before comparing pixels across releases. A new placement stores offsets clamped to the cell dimensions known at insertion. Older writers could store larger offsets.

Starting with v0.22.0, an OSC terminated by ESC dispatches at that byte. A checkpoint before the final backslash can already contain the resulting event. A v0.21.0 checkpoint at the same position retains a pending OSC instead. Restoration preserves the writer's decision. Feed only the unread suffix and drain events normally to avoid duplicate requests.

```rust
use ratty_vt::Terminal;

let mut term = Terminal::new(8, 2, 20).unwrap();
assert_eq!(term.feed(b"abc\xe7"), 4);
let image = term.snapshot().unwrap();
let mut resumed = Terminal::restore(&image).unwrap();
assert_eq!(resumed.feed(b"\x95\x8c!"), 3);
assert_eq!(resumed.plain_text(), "abc界!\n");
```

`restore` returns a new terminal. Keep the current instance until restoration succeeds. Use `snapshot_with_limit(bytes)` and `restore_with_limit(image, bytes)` for a smaller encoded size budget. Both methods enforce a 128 MiB ceiling. This bound applies to image length. Working storage and expanded cells can require additional memory.

## State and host responsibilities

- The image includes the active and retained screens, history and page policy, wrap flags, cells and styles, links and prompt annotations, tracked endpoints, cursors and saved attributes, keyboard stacks, modes and saved modes, margins, tabs, damage, host metrics, opt-in settings, partial parser input, and queued events in order.
- Repaint the full surface once after attaching a new renderer. The image preserves previously recorded damage. Allocation caches and discarded rows are omitted.
- Restoration performs no I/O. Draining the queue returns pending requests and replies. Only the active PTY owner should transmit replies. Reapply host permissions before processing requests. Replaying an image twice can repeat an external effect.
- The host persists the PTY stream offset, process and connection state, pointer encoder, clipboard transactions, external image sources, renderer caches, notification store, and other application state independently. Restart incremental searches after restoration. Restoring a terminal cannot restart the shell that produced its bytes.
- Treat snapshots as sensitive, trusted local data. They can contain command lines, scrollback, partial control strings, and clipboard contents. Keep access restricted and use host-provided protection for storage and transfer.

## Replay CLI

```sh
replay=bazel-bin/replay/ratty_replay
printf 'abc\347' | "$replay" --snapshot 8 2 1 20 > build/session.bin
{ cat build/session.bin; printf '\225\214!'; } | "$replay" --restore
```

The first visible row reads `abc界!`. The replay header contains the image size as a little-endian u32, the OSC 7501 status as a u8, and the reply byte count as a little-endian u64. The terminal image follows. The CLI consumes its own events while replaying. The header carries its counters across processes.

`--restore` reads this envelope from stdin and feeds all trailing bytes as new output. It takes no positional arguments. Add `--snapshot` to produce another checkpoint or `--dump` to inspect the replay result. These two output options are mutually exclusive.

Use `--restore --resize COLS ROWS` to reflow a saved terminal before processing the unread suffix. Both dimensions must be positive and fit the saved history budget. The CLI counts resize replies even at EOF. It rejects positional dimensions on restore. To make another size change, save the resized session and restore it again.

```sh
printf 'abcdEF' | "$replay" --snapshot 4 2 | "$replay" --restore --resize 8 2
```

The first row now reads `abcdEF`. A partial UTF-8 scalar or control string remains pending across the resize.

Enable Kitty and Sixel decoding for a new session with `--image-limit BYTES`. The default is zero. The maximum is 67,108,864 bytes per screen. Restoring uses the saved image budget and rejects a new limit. The CLI saves decoded pixels and placements in snapshots. Text and `--dump` output still describe terminal cells.

```sh
printf '\033_Ga=T,i=7,f=24,s=1,v=1;/wAA\033\\' | "$replay" --image-limit 4096 --snapshot 8 3 > build/red.bin
"$replay" --restore --snapshot < build/red.bin | cmp build/red.bin -
```

## Image versions 1 through 6

`SNAPSHOT_VERSION` is the highest supported version. Text-only sessions emit version 1 when the REP register can be inferred from the cursor. Version 2 adds cell pins and both image stores, including decoded frames, placement commands, ID counters, animation state, and incomplete transfers. A nondefault Sixel palette selects version 3. It adds 256 RGB triples after the image stores. Restoring version 2 initializes the default registers. Restore accepts all six formats.

Version 4 preserves completed Kitty loops. It uses the version 3 layout, including the palette, followed by a little-endian u32 counter for every stored image in bank and image order before the checksum. The loop field in each image holds the configured limit. Earlier snapshots supply zero completed loops and use the saved remaining budget as their limit. They cannot recover prior loop counts. Version 4 is required only when a stored counter is nonzero, even for unlimited playback because a later command can set a finite limit. A playback state command resets the counter. A limit change alone preserves it.

Version 5 appends placement identities after the version 4 counters. For each screen in bank order, store the next automatic placement ID, then two u32 values per stored placement in insertion order. The first is the placement's automatic ID. The second is the selected parent's automatic ID. Named entries use zero in the corresponding field. The original commands retain the named placement and parent IDs. All fields are little-endian. Decoding rejects duplicate placement keys, inconsistent namespaces, and missing parents.

When automatic IDs form a dense sequence starting at zero and no child needs a nonzero automatic parent ID, the existing versions preserve the same state. Deletion, eviction, or a clear can leave a gap that requires version 5. Earlier images have no record of deleted IDs. Ratty assigns surviving unnamed Kitty placements consecutive numbers in insertion order and resumes each screen's sequence after the last survivor. Sixel entries never consume a Kitty ID.

Version 6 preserves the last printed base scalar for REP after an edit, a screen switch or a cursor movement. Immediately after the version field, read a little-endian u16 base version (1 through 5) and a little-endian u32 scalar. Zero means there is no previous character. Nonzero values must be valid Unicode scalars outside the control ranges. The body then follows the base layout, starting with the column count. One checksum covers the entire header and body.

Versions 1 through 5 recover the previous character from the cell before the cursor, or the current cell with a pending wrap. A wide tail refers to its head. Blank and padding cells have no base. The writer keeps this older encoding whenever the inferred value is exact. An older reader cannot receive a displaced value. Keep the original terminal running if negotiation fails.

Starting with v0.35.0, a resize that moves a saved cursor above the viewport resets the saved column and clears pending wrap. A live cursor clipped by the same resize still applies pending wrap to its new column. Hosts exchanging snapshots with older versions can avoid a difference by processing that resize on the newer side before handoff. The [continuation tests](TESTING.md#snapshot-validation) cover both paths.

By default, restore preserves pending wrap after a backward tab. Native hosts that need the libghostty-vt 1.0.0 restore rule can call `Terminal::restore_with_ghostty_wrap(image, limit)`. It accepts Ratty images and clears pending wrap on active and saved cursors away from the last column on either screen. This changes where the next printable character appears.

Retained renderer surfaces belong to the host and can be rebuilt from the terminal. A large terminal can exceed the 128 MiB snapshot ceiling even when each screen is within its own pixel budget. Handle `TooLarge` before discarding the live terminal.

The library format starts with the eight bytes `RATTYVT\0` and a little-endian u16 version. The [codec](vt/src/snapshot.rs) defines the wire layout. Integer fields use little-endian order. Byte strings have u32 lengths. A screen can mix compact rows with local style palettes and expanded rows with annotated graphemes. Consecutive equal link values can reuse the preceding link definition. The last eight bytes contain an FNV-1a checksum over all preceding image bytes. It detects accidental corruption and provides no authentication. The CLI counters are outside this checksum.

`SnapshotError::UnsupportedVersion` identifies an unknown format. `Invalid` covers malformed data and checksum failures. `TooLarge` indicates an encoded size limit. All six versions are specific to Ratty. Ghostty snapshot data is unsupported. A [fixed replay fixture](tests/fixtures/replay-v1.hex) tests both encoding and decoding. Future incompatible changes require a new version and an explicit migration decision.

## Migrating between releases

Ask the destination for its highest supported format. Call `snapshot_for_reader(max_version, limit)` on the source. It returns the same bytes as `snapshot_with_limit` when the peer can read them. It returns `UnsupportedVersion` before encoding if the peer is too old. Inspect `snapshot_version()` to display the required reader version. The required version can change after a feed or animation tick.

Restore into a new terminal and keep the original until the destination acknowledges the image and unread input offset. Loading version 2 supplies default Sixel registers. Changing one and saving again upgrades the image to version 3. Ratty never discards pixels or palette state to satisfy an older reader.
