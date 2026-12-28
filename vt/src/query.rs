//! Reports use the terminal state at the time the request completes.
use super::{Event, Terminal};

fn number(bytes: &[u8]) -> Option<u16> {
    std::str::from_utf8(bytes).ok()?.parse().ok()
}

// Report each negotiated DEC mode independently of the selected input format.
pub(super) const PRIVATE: &[u16] = &[
    1, 3, 4, 5, 8, 9, 12, 40, 45, 47, 66, 67, 69, 1000, 1002, 1003, 1004, 1005, 1006, 1007, 1015,
    1016, 1035, 1036, 1039, 1045, 1047, 1048, 1049, 2004, 2026, 2027, 2031, 2033, 2048, 5522,
];

impl Terminal {
    /// Opt into reporting the Kitty paste event bit when the host provides
    /// clipboard callbacks. The host still owns Kitty clipboard transactions.
    pub fn set_clipboard_host(&mut self, enabled: bool) {
        self.clipboard_host = enabled;
        if !enabled {
            self.set_private(5522, false);
            self.saved_modes.retain(|&(id, _)| id != 5522);
        }
    }

    pub(super) fn set_private(&mut self, id: u16, on: bool) {
        // DECRQM reports the individual bits. The most recent command
        // selects the effective mouse protocol even if another bit is set.
        match id {
            _ if wrap::tracking_selector(id) => self.input.tracking = if on { id } else { 0 },
            _ if wrap::format_selector(id) => self.input.format = if on { id } else { 0 },
            _ => {}
        }
        if on && !self.modes.contains(&id) {
            self.modes.push(id);
        } else if !on {
            self.modes.retain(|&v| v != id);
        }
    }

    pub(super) fn mode(&mut self, on: bool) {
        // Cursor visibility brackets many editor updates. Avoid moving the
        // parser buffer and scanning a list for this single private mode.
        if self.parser.payload == b"?25" {
            self.cursor.visible = on;
            return;
        }
        let data = std::mem::take(&mut self.parser.payload);
        let private = data.starts_with(b"?");
        for part in data[private as usize..].split(|&b| b == b';').take(32) {
            let Some(code) = number(part) else { continue };
            if private {
                self.apply_private(code, on);
            } else if wrap::ansi_mode(code) {
                self.ansi = (self.ansi & !(1 << code)) | ((on as u32) << code);
            }
        }
        self.parser.payload = data;
    }

    fn apply_private(&mut self, code: u16, on: bool) {
        match code {
            5522 if !self.clipboard_host => {}
            3 => self.column_mode(on),
            5 => {
                if self.modes.contains(&5) != on {
                    self.dirty.reset(self.rows);
                }
                self.set_private(5, on);
            }
            6 => {
                self.origin = on;
                self.cursor.x = if on { self.left_margin } else { 0 };
                self.cursor.y = if on { self.top } else { 0 };
                self.cursor.pending = false;
            }
            69 => {
                self.set_private(69, on);
                if !on {
                    self.left_margin = 0;
                    self.right_margin = self.cols - 1;
                }
            }
            7 => self.autowrap = on,
            25 => self.cursor.visible = on,
            _ if wrap::alternate_mode(code) => {
                self.set_private(code, on);
                self.alternate(code, on);
            }
            1048 => {
                self.set_private(code, on);
                self.escape(wrap::cursor_escape(on as u16) as u8);
            }
            id if PRIVATE.contains(&id) => {
                if id == 2048 && on {
                    self.size_report(48);
                }
                if id == 2033 && on {
                    self.events.push(Event::PtyWrite(b"\x1b[?999;1n".to_vec()));
                }
                if id == 2026 && self.modes.contains(&2026) != on {
                    self.events.push(Event::SynchronizedOutput(on));
                }
                self.set_private(id, on);
            }
            _ => {}
        }
    }

    /// Query the negotiated mode bit. Unknown modes have no state.
    pub fn mode_enabled(&self, private: bool, id: u16) -> Option<bool> {
        Some(match (private, id) {
            (true, 5522) if !self.clipboard_host => return None,
            (true, 6) => self.origin,
            (true, 7) => self.autowrap,
            (true, 25) => self.cursor.visible,
            (true, _) if PRIVATE.contains(&id) => self.modes.contains(&id),
            (false, _) if wrap::ansi_mode(id) => self.ansi & (1 << id) != 0,
            _ => return None,
        })
    }

    pub(super) fn save_modes(&mut self, restore: bool) {
        let data = std::mem::take(&mut self.parser.payload);
        for part in data[1..].split(|&b| b == b';').take(32) {
            let Some(id) = number(part) else { continue };
            let Some(current) = self.mode_enabled(true, id) else {
                continue;
            };
            let entry = self.saved_modes.iter_mut().find(|(n, _)| *n == id);
            if restore {
                let on = entry.map_or(wrap::private_default(id), |v| v.1);
                self.apply_private(id, on);
            } else if let Some(v) = entry {
                v.1 = current;
            } else {
                self.saved_modes.push((id, current));
            }
        }
        self.parser.payload = data;
    }

    pub(super) fn report_mode(&mut self) {
        let data = self.parser.payload.as_slice();
        let Some(raw) = data.strip_suffix(b"$") else {
            return;
        };
        let private = raw.starts_with(b"?");
        let Some(id) = number(&raw[private as usize..]) else {
            return;
        };
        let enabled = self.mode_enabled(private, id).unwrap_or(false);
        let state = match (private, id) {
            (true, 5522) if !self.clipboard_host => 0,
            (true, _) if wrap::dedicated_mode(id) || PRIVATE.contains(&id) => {
                wrap::mode_state(enabled as u16)
            }
            (false, _) if wrap::fixed_reset(id) => 4,
            (false, _) if wrap::ansi_mode(id) => wrap::mode_state(enabled as u16),
            _ => 0,
        };
        let marker = if private { "?" } else { "" };
        self.events.push(Event::PtyWrite(
            format!("\x1b[{marker}{id};{state}$y").into_bytes(),
        ));
    }

    pub(super) fn attributes(&mut self) {
        let reply: &[u8] = match self.parser.payload.first().copied() {
            first if first.is_none_or(|b| wrap::primary_digit(b as u16)) => b"\x1b[?62;22c",
            Some(b'>') => b"\x1b[>1;10;0c",
            Some(b'=') => b"\x1bP!|00000000\x1b\\",
            _ => return,
        };
        self.events.push(Event::PtyWrite(reply.to_vec()));
    }

    pub(super) fn keyboard(&mut self) {
        let data = self.parser.payload.as_slice();
        // Empty CSI u is dispatched as a cursor restore by the parser.
        let (&op, arg) = data.split_first().unwrap();
        let flags = *self.keys.last().unwrap();
        let mut parts = arg.split(|&b| b == b';');
        let n = number(parts.next().unwrap()).unwrap_or(1);
        match op {
            b'?' if arg.is_empty() => self
                .events
                .push(Event::PtyWrite(format!("\x1b[?{flags}u").into_bytes())),
            b'>' if wrap::keyboard_mask(n) => {
                let len = self.keys.len();
                assert!(wrap::stack_depth(len as u64));
                let (evict, depth) = wrap::push_stack(len as u16);
                if evict {
                    self.keys.remove(0);
                }
                self.keys.push(if arg.is_empty() { 0 } else { n as u8 });
                assert_eq!(self.keys.len(), depth as usize);
            }
            b'<' => {
                let len = self.keys.len();
                assert!(wrap::stack_depth(len as u64));
                let (reset, depth) = wrap::pop_stack(len as u16, n);
                self.keys.truncate(depth as usize);
                if reset {
                    self.keys[0] = 0;
                }
            }
            b'=' if wrap::keyboard_mask(n) => {
                let mode = parts.next().and_then(number).unwrap_or(1);
                *self.keys.last_mut().unwrap() = match mode {
                    1 => n as u8,
                    2 => flags | n as u8,
                    3 => flags & !(n as u8),
                    _ => flags,
                };
            }
            _ => {}
        }
    }
}

fn hex(out: &mut Vec<u8>, data: &[u8]) {
    for &b in data {
        out.push(wrap::hex_digit((b >> 4) as u16) as u8);
        out.push(wrap::hex_digit((b & 15) as u16) as u8);
    }
}

fn capability(key: &[u8]) -> Option<Event> {
    // Decode names case-insensitively in hex, preserving case in terminfo names.
    if !wrap::capability_length(key.len() as u64) {
        return None;
    }
    let mut name = Vec::new();
    for pair in key.chunks(2) {
        let hi = (pair[0] as char).to_digit(16)?;
        let lo = (pair[1] as char).to_digit(16)?;
        name.push((hi * 16 + lo) as u8);
    }
    let value: &[u8] = match name.as_slice() {
        b"Tc" | b"am" | b"bce" | b"AX" | b"Su" => b"",
        b"Ms" => b"\\E]52;%p1%s;%p2%s\\007",
        b"RGB" => b"8",
        b"Co" | b"colors" => b"256",
        b"setrgbf" => b"\\E[38:2:%p1%d:%p2%d:%p3%dm",
        b"setrgbb" => b"\\E[48:2:%p1%d:%p2%d:%p3%dm",
        b"Smulx" => b"\\E[4:%p1%dm",
        b"u7" => b"\x1b[6n",
        b"clear" => b"\x1b[H\x1b[2J",
        b"cup" => b"\\E[%i%p1%d;%p2%dH",
        b"smul" => b"\x1b[4m",
        _ => return None,
    };
    let mut reply = b"\x1bP1+r".to_vec();
    hex(&mut reply, &name);
    if !value.is_empty() {
        reply.push(b'=');
        hex(&mut reply, value);
    }
    reply.extend_from_slice(b"\x1b\\");
    Some(Event::PtyWrite(reply))
}

impl Terminal {
    pub(super) fn finish_dcs(&mut self) {
        let data = &self.parser.payload;
        if let Some(keys) = data.strip_prefix(b"+q") {
            for key in keys.split(|&b| b == b';').take(256) {
                if let Some(event) = capability(key) {
                    self.events.push(event);
                }
            }
        } else if let Some(setting) = data.strip_prefix(b"$q") {
            let status = match setting {
                b"m" => self.style.report(),
                b"s" if self.modes.contains(&69) => {
                    format!("{};{}s", self.left_margin + 1, self.right_margin + 1)
                }
                b"r" => format!("{};{}r", self.top + 1, self.bottom + 1),
                b" q" => format!("{} q", self.cursor_shape),
                _ if !wrap::status_length(setting.len() as u64) => return,
                _ => String::new(),
            };
            let ok = !status.is_empty() as u8;
            self.events.push(Event::PtyWrite(
                format!("\x1bP{ok}$r{status}\x1b\\").into_bytes(),
            ));
        }
    }
}
