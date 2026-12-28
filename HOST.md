# Integrating a terminal host

Ratty owns the VT parser, viewport, history, modes, input encoders, and event queue. The host owns the process, PTY, keyboard layout, scheduling, focus, notifications, and display. See the [library example](README.md#embed-the-library) and [live PTY tests](bench/test_pty.py).

## Connecting a PTY

1. Create a terminal with the viewport dimensions and a bounded history policy. Use the same grid dimensions for the PTY. Send pixel metrics on resize.
2. Pass each output buffer to `feed`. Advance by the consumed byte count. Drain events before retrying an unconsumed suffix, including a zero-byte return.
3. Send replies from the live PTY owner exactly once. Queue partial writes and preserve their order. A mirror must never duplicate them. The [reference host](bench/negotiation.py) demonstrates this with byte and time limits.
4. Route titles, working directories, bells, progress, and program status to the correct pane. For OSC 7501, preserve IDs, kinds, progress, app names, titles, messages, clear scope, and the request terminator. See the [capability response](bench/src/main.rs). The host owns per-pane storage, prompt and exit handling, timestamps, read state, and notifications.
5. Collect dirty rows and cursor changes. Call `visit_dirty_rows(|y| ...)` to consume row indices in order without allocating a list, or `take_dirty_rows()` to collect them. Either call clears the row flags. Use `Cells::visit` for sequential rendering to keep compact rows intact. Check the active screen after switching buffers.

## Keeping a scroll position

Use `feed_with_history(bytes)` in place of `feed(bytes)` when tracking a viewport above the bottom. The first return value is the consumed prefix length. The second counts physical rows appended to primary history during that prefix, including delayed wraps and appends that evict a whole page. A full-width scroll starting at row zero counts even if a bottom margin protects a footer. A nonzero top margin, a narrower region, a disabled history budget, or an alternate screen contributes zero. Deleting lines with DL also contributes zero. A primary history clear, terminal reset or grid size change returns `None` for the prefix. A column change can reflow even the hidden primary screen, including when the same prefix restores the original width.

For authorized image data, use `feed_with_images_and_history(bytes, sources)` on the call that consumes the packet terminator. The count includes scrolling caused by image placement.

If the old offset was positive, add the reported count and clamp to the retained history length. Leave zero at the bottom and reset to zero on `None`. Retry only the unconsumed suffix after draining events. The count is local to the call and leaves the snapshot format unchanged.

`primary_screen()` borrows the primary history and viewport even while an alternate screen is visible. Use `history()` and `viewport()` for the active screen. Neither query consumes dirty rows.

## Encoding input

Keep input events in order with application output, resizes, and PTY replies. Encoding returns bytes directly. It does not enqueue a `PtyWrite` event. An empty result means the host has nothing to send. See the [example](README.md#encoding-host-input) and [feature matrix](COMPATIBILITY.md).

- Use `KeyEvent::press(key, text)` for simple presses. Supply the physical [key](vt/src/keys.rs) and committed UTF-8 text, or an empty string for a special key. For other layouts and IMEs, set `unshifted`, `consumed`, `mods`, and `composing` from the platform. Set `action` to `KeyAction::Repeat` or `KeyAction::Release` when appropriate. Call `term.encode_key(event)` even for releases. Kitty flags can enable release reports.
- Keep one `MouseEncoder::default()` per pointer. Call `encoder.encode(&term, event)` with signed pixel coordinates relative to the grid, excluding padding. Set cell metrics with `resize_with_pixels`. The fallback is one pixel per cell. Use button 1 for left, 2 for right, 3 for middle, 4 through 7 for wheels, and 8 or 9 for additional buttons. Include the held button for a drag and update `any_button_pressed`. Reset the encoder when switching surfaces to discard the previous cell. When `term.alternate_scroll()` is true, the host can translate wheel steps into arrow keys.
- Check `term.paste_needs_confirmation(bytes)` before a paste. It flags an embedded closing marker and unbracketed line breaks. Apply your clipboard policy and call `term.encode_paste(bytes)` only after approval. Ratty replaces selected control bytes with spaces and converts unbracketed LF to CR.
- In the native library, call `term.encode_color_scheme(dark)` when the host theme changes. Send the returned bytes to the PTY. DEC mode 2031 enables dark and light reports. While disabled, the method returns an empty slice.
- Call `term.encode_focus(focused)` on focus changes. Mode 1004 controls whether it produces a report.

## Annotations and clipboard

OSC 8 sets `cell.annotation.link` to a shared URI and optional explicit ID. An empty URI closes the current link. Both halves of a wide glyph carry the link. Treat targets as untrusted text. Apply the host's URI policy and require user action before opening a link.

OSC 133 marks cells with `Semantic::Prompt`, `Input`, or `Output`. Use `semantic()` for the current pen and `cursor_at_prompt()` for the active prompt context. Alternate screens always report false for the latter. A and N start a fresh prompt, P starts one in place, B and I mark input, C and D mark output, and L requests a fresh line. I clears the input role at line feed. `Event::Prompt` retains the marker and options, including the exit status in D. Ratty does not execute shell actions.

OSC 52 delivers `Event::Clipboard`. For `Clipboard::Write { targets, data }`, check permission for the destination and validate the decoded bytes before changing the clipboard. Empty data requests clearing it. For `Clipboard::Read(query)`, inspect `query.targets()` and obtain approval before reading anything. Send `query.reply(&bytes)` once through the originating PTY. Deny a request by dropping it. Never use the probe's automatic test policy in a real host.

A single p or s selects primary or selection storage. An empty selector or another single byte routes to c. Multiple selectors and invalid Base64 are ignored. The 4,096-byte OSC limit includes the command and encoded payload. `set_clipboard_host(true)` opts into DEC 5522 mode reporting and survives reset. It grants no clipboard permissions. The same setting enables `Event::KittyClipboard`. The host retains ownership of the transaction.

### Kitty clipboard and graphics

Call `set_clipboard_host(true)` to receive `Event::KittyClipboard` and negotiate mode 5522. Keep one `clipboard::Transactions::new(byte_limit)` per PTY. Pass each [OSC 5522](https://sw.kovidgoyal.net/kitty/clipboard/) packet to `accept` in order. The return value is optional while a write is incomplete.

- For `Action::Read(request)`, check the requested selection and obtain consent. Supply only approved `Content` items to `request.read_contents`. A dot requests a MIME listing. Ratty lists up to 16 formats and answers up to four individual formats, with 4,096 decoded bytes per data chunk. Use `read_reply` for one format or `deny` to refuse.
- For `Action::Write(request, contents)`, authorize the destination and replace all formats atomically. Return `request.write_reply(accepted)` with the actual outcome. The assembler validates split Base64 groups, supports up to 64 formats and 64 aliases with shared storage, and caps the cumulative decoded write budget at 64 MiB. Each incoming OSC body is limited to 4,096 bytes.
- Send `Action::Reply(bytes)` in stream order. Call `reset()` on the assembler for RIS, cancellation, disconnect, or a change in authorization. Pending host transactions are external to terminal snapshots.
- For a user paste, `clipboard_paste(primary, available, grant)` returns an unsolicited listing when mode 5522 is active and the host supplies a one-time grant of 1 to 128 bytes. The host generates the grant and checks the follow-up request's `grant()` against its selection, lifetime, and intended recipient. Consume it once. Treat `requester()` as an untrusted label. Ratty has no OS clipboard access.

Use [built-in image decoding and rendering](GRAPHICS.md) or call `set_graphics_host(true)` to receive raw `Event::Graphics` packets. `Graphics::Kitty` includes the leading G of the APC body. `Graphics::Sixel` includes the numeric DCS parameters and q. Raw bodies exclude ST and are limited to 4,096 bytes. On `Overflow`, discard pending fragments. In raw mode the host owns decoding, storage, rendering, and replies.

### Display modes

Mode 5 invalidates the viewport on transitions. Use `mode_enabled(true, 5)` when choosing display colors. Mode 40 permits mode 3 to switch the grid between 80 and 132 columns within the cell budget. Recheck `dimensions()` after feeding output. Size reports continue to describe the last host resize.

## Extracting text

`select_word(point)` uses the default libghostty-vt word delimiters. Adjacent delimiters form their own run. The lookup follows a wide tail or margin spacer to its owning glyph. `select_word_between(start, end)` skips unwritten cells in either direction and selects the entire first run found, even if it extends beyond the search range. Both methods return inclusive, untracked coordinates. Use `set_selection` to track the result across edits.

`select_all()` returns the range between the first and last nonblank glyphs on the active screen, including history. `select_line(point)` follows soft wraps in both directions and trims outer spaces and tabs. Both return `None` for blank ranges. Line selection ignores semantic prompt boundaries. `logical_text()` joins soft wraps across retained history and the viewport and trims spaces at hard line ends. `plain_text()` only covers physical viewport rows. `extract(selection)` accepts reversed endpoints, expands a partial wide glyph, skips margin padding, and returns `None` for invalid coordinates. Rectangles keep physical line breaks. `search(needle, limit)` returns no results for an empty query or zero limit. It scans retained text with a rolling window of source coordinates. Use `start_search` for batches and `set_selection` to track a result. The limit bounds the result count. Search reads compact cells without expanding the rows.

## Additional checks before production use

- Validate resize and reflow with your own sessions. Bound history in both lines and bytes. Measure memory with the intended number of background panes.
- Use [versioned snapshots](SNAPSHOT.md) for persistent sessions. Compare resumed output and events against uninterrupted execution at every byte boundary. The replay dump omits state required for restoration.
- Test platform key mapping, pointer coordinates, and clipboard permissions with the host. Test selection and hyperlink behavior separately. The public comparison covers the fields listed in the [protocol](bench/README.md).
