# Integrating a terminal host

Ratty owns the VT parser, viewport, history, modes, input encoders, and event queue. The host owns the process, PTY, keyboard layout, scheduling, focus, notifications, and display. See the [library example](README.md#embed-the-library) and [live PTY tests](bench/test_pty.py).

## Connecting a PTY

1. Create a terminal with the viewport dimensions and a bounded history policy. Use the same grid dimensions for the PTY. Send pixel metrics on resize.
2. Pass each output buffer to `feed`. Advance by the consumed byte count. Drain events before retrying an unconsumed suffix, including a zero-byte return.
3. Send replies from the live PTY owner exactly once. Queue partial writes and preserve their order. A mirror must never duplicate them. The [reference host](bench/negotiation.py) demonstrates this with byte and time limits.
4. Route titles, working directories, bells, progress, and program status to the correct pane. For OSC 7501, preserve IDs, kinds, progress, app names, titles, messages, clear scope, and the request terminator. See the [capability response](bench/src/main.rs). The host owns per-pane storage, prompt and exit handling, timestamps, read state, and notifications.
5. Collect dirty rows and cursor changes. Use `Cells::visit` for sequential rendering to keep compact rows intact. Check the active screen after switching buffers.

## Encoding input

Keep input events in order with application output, resizes, and PTY replies. Encoding returns bytes directly. It does not enqueue a `PtyWrite` event. An empty result means the host has nothing to send. See the [example](README.md#encoding-host-input) and [feature matrix](COMPATIBILITY.md).

- Use `KeyEvent::press(key, text)` for simple presses. Supply the physical [key](vt/src/keys.rs) and committed UTF-8 text, or an empty string for a special key. For other layouts and IMEs, set `unshifted`, `consumed`, `mods`, and `composing` from the platform. Set `action` to `KeyAction::Repeat` or `KeyAction::Release` when appropriate. Call `term.encode_key(event)` even for releases. Kitty flags can enable release reports.
- Keep one `MouseEncoder::default()` per pointer. Call `encoder.encode(&term, event)` with signed pixel coordinates relative to the grid, excluding padding. Set cell metrics with `resize_with_pixels`. The fallback is one pixel per cell. Use button 1 for left, 2 for right, 3 for middle, 4 through 7 for wheels, and 8 or 9 for additional buttons. Include the held button for a drag and update `any_button_pressed`. Reset the encoder when switching surfaces to discard the previous cell. When `term.alternate_scroll()` is true, the host can translate wheel steps into arrow keys.
- Check `term.paste_needs_confirmation(bytes)` before a paste. It flags an embedded closing marker and unbracketed line breaks. Apply your clipboard policy and call `term.encode_paste(bytes)` only after approval. Ratty replaces selected control bytes with spaces and converts unbracketed LF to CR.
- Call `term.encode_focus(focused)` on focus changes. Mode 1004 controls whether it produces a report.

## Annotations and clipboard

OSC 8 sets `cell.annotation.link` to a shared URI and optional explicit ID. An empty URI closes the current link. Both halves of a wide glyph carry the link. Treat targets as untrusted text. Apply the host's URI policy and require user action before opening a link.

OSC 133 marks cells with `Semantic::Prompt`, `Input`, or `Output`. Use `semantic()` for the current pen and `cursor_at_prompt()` for the active prompt context. Alternate screens always report false for the latter. A and N start a fresh prompt, P starts one in place, B and I mark input, C and D mark output, and L requests a fresh line. I clears the input role at line feed. `Event::Prompt` retains the marker and options, including the exit status in D. Ratty does not execute shell actions.

OSC 52 delivers `Event::Clipboard`. For `Clipboard::Write { targets, data }`, check permission for the destination and validate the decoded bytes before changing the clipboard. Empty data requests clearing it. For `Clipboard::Read(query)`, inspect `query.targets()` and obtain approval before reading anything. Send `query.reply(&bytes)` once through the originating PTY. Deny a request by dropping it. Never use the probe's automatic test policy in a real host.

A single p or s selects primary or selection storage. An empty selector or another single byte routes to c. Multiple selectors and invalid Base64 are ignored. The 4,096-byte OSC limit includes the command and encoded payload. `set_clipboard_host(true)` opts into DEC 5522 mode reporting and survives reset. It grants no clipboard permissions. The same setting enables `Event::KittyClipboard`. The host retains ownership of the transaction.

### Kitty clipboard and graphics

OSC 5522 support is experimental. Validate the target and get consent for every operation. Ignore untrusted identity claims. The API does not implement password grants.

- `KittyOperation::Read` carries a list of MIME types. After approval use `read_reply(mime, data)` for one requested type. The reply echoes the filtered ID, primary selection, and terminator. Supply listing data explicitly for a targets request.
- `Write` starts a fresh transaction. Keep the original request, stage `Data` fragments by MIME type, and decode each Base64 stream with strict validation and a host size limit. A fragment may end within a Base64 group. On `Commit`, finish validation and obtain consent before replacing any contents. Use `write_reply(accepted)` on the original request. Discard staged data on `Abort`, reset, replacement, cancellation, or disconnect. MIME aliases are unsupported. The per-packet OSC limit applies.
- `set_graphics_host(true)` enables `Event::Graphics` and survives reset. `Graphics::Kitty` includes the leading G of the APC body. `Graphics::Sixel` includes the numeric DCS parameters and q. Each body excludes ST and is limited to 4,096 bytes. `Overflow` signals that the host should discard pending fragments. Apply host resource and access limits before decoding. Ratty provides packet delivery only. The host handles image storage, placement, rendering, and replies.

### Display modes

Mode 5 invalidates the viewport on transitions. Use `mode_enabled(true, 5)` when choosing display colors. Mode 40 permits mode 3 to switch the grid between 80 and 132 columns within the cell budget. Recheck `dimensions()` after feeding output. Size reports continue to describe the last host resize.

## Extracting text

`logical_text()` joins soft wraps across retained history and the viewport and trims spaces at hard line ends. `plain_text()` only covers physical viewport rows. `extract(selection)` accepts reversed endpoints, expands a partial wide glyph, skips margin padding, and returns `None` for invalid coordinates. Rectangles keep physical line breaks. `search(needle, limit)` returns no results for an empty query or zero limit. It scans retained text with a rolling window of source coordinates. Use `start_search` for batches and `set_selection` to track a result. The limit bounds the result count. Search reads compact cells without expanding the rows.

## Additional checks before production use

- Validate resize and reflow with your own sessions. Bound history in both lines and bytes. Measure memory with the intended number of background panes.
- Use [versioned snapshots](SNAPSHOT.md) for persistent sessions. Compare resumed output and events against uninterrupted execution at every byte boundary. The replay dump omits state required for restoration.
- Test platform key mapping, pointer coordinates, and clipboard permissions with the host. Test selection and hyperlink behavior separately. The public comparison covers the fields listed in the [protocol](bench/README.md).
