# Integrating a terminal host

Ratty owns the VT parser, viewport, history, modes, and event queue. The host owns the process, PTY, input encoding, scheduling, focus, notifications, and display. See the [library example](README.md#embed-the-library) and [live PTY tests](bench/test_pty.py).

## Connecting a PTY

1. Create a terminal with the viewport dimensions and a bounded history policy. Use the same grid dimensions for the PTY. Send pixel metrics on resize.
2. Pass each output buffer to `feed`. Advance by the consumed byte count. Drain events before retrying an unconsumed suffix, including a zero-byte return.
3. Send replies from the live PTY owner exactly once. Queue partial writes and preserve their order. A mirror must never duplicate them. The [reference host](bench/negotiation.py) demonstrates this with byte and time limits.
4. Route titles, working directories, bells, progress, and program status to the correct pane. For OSC 7501, preserve IDs, kinds, progress, app names, titles, messages, clear scope, and the request terminator. See the [capability response](bench/src/main.rs). The host owns per-pane storage, prompt and exit handling, timestamps, read state, and notifications.
5. Collect dirty rows and cursor changes. Use `Cells::visit` for sequential rendering to keep compact rows intact. Check the active screen after switching buffers.

## Additional checks before production use

- Validate resize and reflow with your own sessions. Bound history in both lines and bytes. Measure memory with the intended number of background panes.
- If your application needs persistent sessions, define a versioned snapshot format. Include modes, tab stops, both buffers, cursor, history, and partial parser state. Compare resumed output and events against uninterrupted execution at every byte boundary. The replay dump omits state required for restoration.
- Test key, mouse, and paste encoding in the host, including application cursor mode and Kitty keyboard flags. Test selection and hyperlink behavior separately. The public comparison covers the fields listed in the [protocol](bench/README.md).
