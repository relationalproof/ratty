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

## Additional checks before production use

- Validate resize and reflow with your own sessions. Bound history in both lines and bytes. Measure memory with the intended number of background panes.
- If your application needs persistent sessions, define a versioned snapshot format. Include modes, tab stops, both buffers, cursor, history, and partial parser state. Compare resumed output and events against uninterrupted execution at every byte boundary. The replay dump omits state required for restoration.
- Test platform key mapping, pointer coordinates, and clipboard permissions with the host. Test selection and hyperlink behavior separately. The public comparison covers the fields listed in the [protocol](bench/README.md).
