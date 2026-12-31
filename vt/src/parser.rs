//! Keep control strings and partial UTF-8 sequences across feed calls.
use super::{Event, Terminal};

const CSI_LIMIT: usize = 128;
const OSC_LIMIT: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum State {
    Ground,
    Esc,
    Intermediate,
    Csi,
    Osc,
    OscEsc,
    Dcs,
    Opaque,
    OpaqueEsc,
    Apc,
    KittyEsc,
    SixelEsc,
}

pub(super) fn sixel(data: &[u8]) -> bool {
    data.iter().find(|&&b| !b.is_ascii_digit() && b != b';') == Some(&b'q')
}

// External media require authorization in the call that completes ST.
// Check only the control fields. A payload can contain arbitrary bytes.
fn direct_kitty(data: &[u8]) -> bool {
    let header = data[1..].split(|&b| b == b';').next().unwrap();
    header.split(|&b| b == b',').all(|field| !field.starts_with(b"t=") || field == b"t=d")
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Parser {
    pub(super) state: State,
    pub(super) payload: Vec<u8>,
    pub(super) utf: Vec<u8>,
}

impl Parser {
    pub(super) fn new() -> Self {
        Self {
            state: State::Ground,
            payload: Vec::new(),
            utf: Vec::new(),
        }
    }

    // One extra byte marks overflow. Never dispatch a truncated command.
    fn collect(&mut self, b: u8, limit: usize) {
        if self.payload.len() <= limit {
            self.payload.push(b);
        }
    }
}

// A valid group has no high bits, no borrow when subtracting 32
// per lane, and no high bits after adding one (which catches DEL).
fn ascii_mask(bytes: &[u8]) -> u64 {
    let word = u64::from_le_bytes(bytes[..8].try_into().unwrap());
    let invalid = word | word.wrapping_sub(0x2020202020202020) | word.wrapping_add(0x0101010101010101);
    invalid & 0x8080808080808080
}

fn ascii_len(bytes: &[u8]) -> usize {
    let mut i = 0;
    // Check independent words together on long runs. Resolve a mixed
    // block in byte order below to preserve the first control boundary.
    while bytes.len() - i >= 32 {
        let block = &bytes[i..i + 32];
        let first = ascii_mask(block);
        let mask = first | ascii_mask(&block[8..])
            | ascii_mask(&block[16..]) | ascii_mask(&block[24..]);
        if mask != 0 {
            if first != 0 {
                return i + first.trailing_zeros() as usize / 8;
            }
            i += 8;
            break;
        }
        i += 32;
    }
    while bytes.len() - i >= 8 {
        let mask = ascii_mask(&bytes[i..]);
        // Carries and borrows can affect later lanes only. The first
        // high bit in little-endian order identifies the exact boundary.
        if mask != 0 {
            return i + mask.trailing_zeros() as usize / 8;
        }
        i += 8;
    }
    while i < bytes.len() && (32..=126).contains(&bytes[i]) {
        i += 1;
    }
    i
}

fn triple(input: &[u8]) -> Option<char> {
    if input.len() < 3
        || input[0] & 0xf0 != 0xe0
        || input[1] & 0xc0 != 0x80
        || input[2] & 0xc0 != 0x80
    {
        return None;
    }
    let cp =
        ((input[0] as u32 & 15) << 12) | ((input[1] as u32 & 63) << 6) | (input[2] as u32 & 63);
    if !wrap::triple_scalar(cp) {
        return None;
    }
    char::from_u32(cp)
}

// A CRLF can introduce a very short row in a long write. Find the
// next control in the first word before scanning the rest in blocks.
fn line_prefix(bytes: &[u8]) -> usize {
    if bytes.len() < 8 {
        return ascii_len(bytes);
    }
    let mask = ascii_mask(bytes);
    if mask != 0 {
        return mask.trailing_zeros() as usize / 8;
    }
    8 + ascii_len(&bytes[8..])
}

impl Terminal {
    #[inline]
    fn can_print_ascii(&self, b: u8) -> bool {
        (32..=126).contains(&b)
            && !self.partial_width()
            && (!self.cursor.pending || self.cursor.x + 1 == self.cols)
            && self.autowrap
            && !self.annotating()
            && self.ansi & (1 << 4) == 0
    }

    fn ascii_run(&mut self, bytes: &[u8]) -> usize {
        if self.cursor.pending {
            self.grid[self.cursor.y as usize].wrapped = true;
            self.dirty.mark(self.cursor.y as usize);
            self.line_feed();
            self.cursor.x = 0;
        }
        let x = self.cursor.x as usize;
        let y = self.cursor.y as usize;
        let n = ascii_len(&bytes[..bytes.len().min(self.cols as usize - x)]);
        self.write_ascii(x, y, &bytes[..n]);
        if n < bytes.len()
            && self.cursor.y + 1 == self.rows
            && self.top == 0
            && self.bottom == self.cursor.y
            && self.style == super::Style::plain()
            && !self.pen.clear_eol
        {
            return n + self.scroll_ascii(&bytes[n..]);
        }
        n
    }

    #[inline]
    fn write_ascii(&mut self, x: usize, y: usize, bytes: &[u8]) {
        let n = bytes.len();
        if (x < 2 && y > 0 && self.grid[y - 1].cells.has_padding())
            || !self.grid[y].cells.ascii(x, bytes, self.style)
        {
            for &b in bytes {
                self.print_scalar(b as char, false);
            }
        } else {
            self.dirty.mark(y);
            self.cursor.pending = x + n == self.cols as usize;
            self.cursor.x = ((x + n) as u16).min(self.cols - 1);
        }
        self.previous_char = Some(bytes[n - 1] as char);
    }

    // Recycle the top row directly or exchange it with scrollback.
    // Fill its printable prefix once and erase only the remaining columns.
    fn scroll_ascii(&mut self, bytes: &[u8]) -> usize {
        let cols = self.cols as usize;
        let y = self.bottom as usize;
        let limit = if self.is_alternate() { 0 } else { self.budget.limit() };
        let mut i = 0;
        // Empty CRLF rows scroll too. REP still needs the last printable byte.
        let mut last = 0;
        while i < bytes.len() {
            let crlf = bytes[i..].starts_with(b"\r\n");
            if !crlf && !self.cursor.pending {
                break;
            }
            let start = if crlf { i + 2 } else { i };
            let line = &bytes[start..][..cols.min(bytes.len() - start)];
            let n = if crlf { line_prefix(line) } else { ascii_len(line) };
            if n == 0 && !crlf {
                break;
            }
            if !crlf {
                self.grid[y].wrapped = true;
            }
            let slot = self.grid.first;
            self.grid.scroll();
            if limit == 0 {
                self.grid.continued = self.grid.rows[slot].wrapped;
            } else {
                self.archive_scrolled_row(slot, limit);
            }
            let row = &mut self.grid.rows[slot];
            row.wrapped = false;
            let cells = &mut row.cells.storage;
            if cells.expanded.get_mut().is_some() {
                cells.expanded.take();
            }
            cells.palette.clear();
            for (cell, &b) in cells.codes[..n].iter_mut().zip(&bytes[start..start + n]) {
                *cell = b as u32;
            }
            cells.codes[n..].fill(0);
            self.cursor.x = n.min(cols - 1) as u16;
            self.cursor.pending = n == cols;
            i = start + n;
            if n != 0 {
                last = i;
            }
        }
        if last != 0 {
            self.previous_char = Some(bytes[last - 1] as char);
        }
        if i != 0 {
            self.dirty.reset(self.rows);
        }
        i
    }

    // A partial or invalid sequence must go through the incremental decoder.
    // Batch adjacent wide scalars up to the first edit boundary or margin.
    fn triples(&mut self, bytes: &[u8]) -> usize {
        let Some(first) = triple(bytes) else {
            return 0;
        };
        if !self.partial_width()
            && !self.cursor.pending
            && self.ansi & (1 << 4) == 0
            && !self.annotating()
            && self.cursor.x + 1 < self.cols
            && super::glyph::simple_wide(first)
        {
            let x = self.cursor.x as usize;
            let y = self.cursor.y as usize;
            let rest = bytes[3..]
                .chunks_exact(3)
                .map_while(triple)
                .take_while(|&ch| super::glyph::simple_wide(ch));
            let chars = std::iter::once(first).chain(rest);
            let (n, last) = self.grid[y].cells.wide_run(x, chars, self.style);
            if n != 0 {
                let end = (x + 2 * n) as u16;
                self.dirty.mark(y);
                self.cursor.pending = end == self.cols;
                self.cursor.x = end.min(self.cols - 1);
                self.previous_char = last;
                return 3 * n;
            }
        }
        self.print(first);
        3
    }

    /// Opt into bounded graphics packets. The host owns decoding and rendering.
    pub fn set_graphics_host(&mut self, enabled: bool) {
        if self.rasters.is_some() {
            self.set_image_limit(0);
        }
        self.graphics_host = enabled;
    }

    // A cursor-only write or a short edit in a compact row cannot displace
    // a pinned image. A virtual placement can still depend on the edited
    // columns, even if its placeholder has no combining marks.
    #[inline(never)]
    fn keeps_image_anchors(&self, bytes: &[u8]) -> bool {
        if bytes.is_empty() {
            return true;
        }
        if self.parser.state != State::Ground || !self.parser.utf.is_empty() {
            return false;
        }
        if matches!(bytes, b"\r" | b"\x1b[?25h" | b"\x1b[?25l") {
            return true;
        }
        let text = match bytes {
            [27, b'[', b'?', b'2', b'5', b'l', _, 27, b'[', b'?', b'2', b'5', b'h'] => {
                &bytes[6..7]
            }
            _ => bytes,
        };
        let x = self.cursor.x as usize;
        if !wrap::edit_fits(self.cursor.pending as u64, text.len() as u64, (self.cols as usize - x) as u64)
            || !self.can_print_ascii(text[0]) || ascii_len(text) != text.len()
        {
            return false;
        }
        let row = &self.grid[self.cursor.y as usize].cells.storage;
        row.expanded.get().is_none()
            && row.codes[x..x + text.len()].iter().all(|&c| c & 0x1fffff != 0x10eeee)
    }

    /// Return the number of bytes consumed. Drain events and retry the suffix
    /// on short writes, including a zero return when the queue is full.
    pub fn feed(&mut self, bytes: &[u8]) -> usize {
        self.feed_with_images(bytes, &[])
    }

    /// Provide authorized external image sources when the packet terminator arrives.
    pub fn feed_with_images(
        &mut self,
        bytes: &[u8],
        sources: &[super::graphics::Source<'_>],
    ) -> usize {
        if self.rasters.is_some() && !self.keeps_image_anchors(bytes) {
            self.rasters.as_mut().unwrap().invalidate();
        }
        let mut i = 0;
        while i < bytes.len() {
            let b = bytes[i];
            // A mode list can produce up to 32 reports. RIS can release a hold before reset.
            if self.events.len() >= 256
                || (self.events.len() == 255
                    && self.parser.state == State::Esc
                    && b == b'c'
                    && self.modes.contains(&2026))
                || (!self.events.is_empty()
                    && wrap::dcs_interruption(b as u16)
                    && self.parser.state == State::Dcs
                    && self.parser.payload.starts_with(b"+q")
                    && self.parser.payload.len() / 5 + self.events.len() > 256)
                || (self.events.len() > 224
                    && self.parser.state == State::Csi
                    && wrap::mode_burst(b as u16))
            {
                break;
            }
            if self.parser.state == State::Ground && self.parser.utf.is_empty() {
                if self.can_print_ascii(b) {
                    i += self.ascii_run(&bytes[i..]);
                    continue;
                }
                // Dispatch a complete CSI in one pass. Split tokens, embedded
                // controls, and a nearly full queue use the streaming path.
                if b == 27 && bytes.get(i + 1) == Some(&b'[') && self.events.len() <= 224 {
                    let rest = &bytes[i + 2..];
                    // Editors frequently bracket small writes with DECTCEM.
                    // Retain the same completed CSI payload for snapshots.
                    if rest.starts_with(b"?25") && matches!(rest.get(3), Some(b'h' | b'l')) {
                        if self.parser.payload != b"?25" {
                            self.parser.payload.clear();
                            self.parser.payload.extend_from_slice(b"?25");
                        }
                        self.cursor.visible = rest[3] == b'h';
                        i += 6;
                        // A printable keystroke between two visibility commands
                        // cannot emit events or change the completed CSI payload.
                        if let [ch, 27, b'[', b'?', b'2', b'5', op @ (b'h' | b'l'), ..] = &rest[4..] {
                            if !self.cursor.pending && self.can_print_ascii(*ch) {
                                let cursor = self.cursor;
                                self.write_ascii(cursor.x as usize, cursor.y as usize, &rest[4..5]);
                                self.cursor.visible = *op == b'h';
                                i += 7;
                            }
                        }
                        continue;
                    }
                    // Avoid scanning, copying a variable-length slice, and
                    // building the parameter table for common standalone SGR.
                    // Snapshots still include the exact completed parameters.
                    match rest {
                        [b'0', b'm', ..] => {
                            self.parser.payload.clear();
                            self.parser.payload.push(b'0');
                            self.style = super::Style::plain();
                            i += 4;
                            continue;
                        }
                        [kind @ (b'3' | b'4' | b'9'), digit @ b'0'..=b'7', b'm', ..] => {
                            let color = super::Color::Indexed(*digit - b'0' + if *kind == b'9' { 8 } else { 0 });
                            if *kind == b'4' {
                                self.style.bg = color;
                            } else {
                                self.style.fg = color;
                            }
                            self.parser.payload.clear();
                            self.parser.payload.extend_from_slice(&rest[..2]);
                            i += 5;
                            continue;
                        }
                        _ => {}
                    }
                    let mut end = 0;
                    while end < rest.len() && end < CSI_LIMIT && (32..64).contains(&rest[end]) {
                        end += 1;
                    }
                    if let Some(&op @ 64..=126) = rest.get(end) {
                        self.parser.payload.clear();
                        self.parser.payload.extend_from_slice(&rest[..end]);
                        self.csi(op);
                        i += end + 3;
                        continue;
                    }
                }
                // A destructive backspace replaces the preceding cell with
                // a space. At the left edge or with a pending wrap, BS can
                // move to another row. Leave those cases to the parser.
                if b == 8 && self.cursor.x > 0 && !self.cursor.pending
                    && bytes[i..].starts_with(b"\x08 \x08") && self.can_print_ascii(b' ')
                {
                    self.cursor.x -= 1;
                    let x = self.cursor.x;
                    self.write_ascii(x as usize, self.cursor.y as usize, b" ");
                    self.cursor.x = x;
                    i += 3;
                    continue;
                }
                if b == b'\r' {
                    self.cursor.x = self.home_column();
                    i += 1;
                    if bytes.get(i) == Some(&b'\n') {
                        self.line_feed();
                        i += 1;
                        // Editors often clear the new line. EL at column zero
                        // covers the entire row unless image pins need repair.
                        if self.cursor.x == 0 && bytes[i..].starts_with(b"\x1b[K")
                            && self.rasters.is_none()
                        {
                            self.parser.payload.clear();
                            self.erase_whole_line();
                            i += 3;
                        }
                    } else if bytes[i..].starts_with(b"\x1b[2K") && self.rasters.is_none() {
                        // Progress displays often clear the row immediately after CR.
                        // Keep the completed EL payload for snapshot equality.
                        self.parser.payload.clear();
                        self.parser.payload.push(b'2');
                        self.erase_whole_line();
                        i += 4;
                    } else {
                        self.cursor.pending = false;
                    }
                    continue;
                }
                if (0xe0..=0xef).contains(&b) {
                    let n = self.triples(&bytes[i..]);
                    if n != 0 {
                        i += n;
                        continue;
                    }
                }
            }
            self.byte(b, sources);
            i += 1;
        }
        self.grid.align();
        i
    }

    /// Transfer all queued events to the caller in stream order.
    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    fn byte(&mut self, b: u8, sources: &[super::graphics::Source<'_>]) {
        use State::*;
        if !self.parser.utf.is_empty() {
            self.parser.utf.push(b);
            match std::str::from_utf8(&self.parser.utf) {
                Ok(s) => {
                    let ch = s.chars().next().unwrap();
                    self.parser.utf.clear();
                    self.print(ch);
                    return;
                }
                Err(e) if e.error_len().is_none() => return,
                Err(_) => {
                    // The offending byte may itself start a new character or escape.
                    self.parser.utf.clear();
                    self.print('�');
                }
            }
        }
        if b == 24 || b == 26 {
            // CAN and SUB end a DCS query just like ESC. Never deliver
            // canceled graphics packets to the host or image decoder.
            if self.parser.state == Dcs && self.parser.payload.len() <= OSC_LIMIT {
                self.finish_dcs();
            }
            self.parser.state = Ground;
            self.parser.payload.clear();
            return;
        }
        let image_limit = if self.rasters.is_some() {
            8 << 20
        } else {
            OSC_LIMIT
        };
        match self.parser.state {
            Dcs => {
                // Dispatch queries on ESC. Keep unknown and oversized
                // payloads opaque until ST so they cannot issue host events.
                if b == 27 {
                    let data = &self.parser.payload;
                    if data.len() <= OSC_LIMIT
                        && (data.starts_with(b"+q") || data.starts_with(b"$q"))
                    {
                        self.parser.state = Esc;
                        self.finish_dcs();
                    } else if self.graphics_host && sixel(data) {
                        self.parser.state = SixelEsc;
                    } else {
                        self.parser.state = OpaqueEsc;
                    }
                } else {
                    self.parser.collect(b, image_limit);
                }
                return;
            }
            Apc => {
                if b == 27 {
                    let data = &self.parser.payload;
                    if !data.starts_with(b"G") {
                        self.parser.state = OpaqueEsc;
                    } else if self.rasters.is_some() && data.len() <= image_limit
                        && direct_kitty(data)
                    {
                        // The built-in decoder executes direct commands on ESC.
                        // Consume the final backslash without replaying the packet.
                        let packet = super::Graphics::Kitty(std::mem::take(&mut self.parser.payload));
                        self.raster_packet(packet, &[]);
                        self.parser.state = OpaqueEsc;
                    } else {
                        self.parser.state = KittyEsc;
                    }
                } else {
                    self.parser.collect(b, image_limit);
                }
                return;
            }
            KittyEsc | SixelEsc => {
                if b == b'\\' {
                    if self.graphics_host {
                        let data = std::mem::take(&mut self.parser.payload);
                        let packet = if data.len() > image_limit {
                            super::Graphics::Overflow
                        } else if self.parser.state == KittyEsc {
                            super::Graphics::Kitty(data)
                        } else {
                            super::Graphics::Sixel(data)
                        };
                        self.raster_packet(packet, sources);
                    }
                    self.parser.state = Ground;
                } else {
                    self.parser.state = if b == 27 { OpaqueEsc } else { Opaque };
                }
                return;
            }
            Opaque | OpaqueEsc => {
                self.parser.state = if b == 27 {
                    OpaqueEsc
                } else if self.parser.state == OpaqueEsc && b == b'\\' {
                    Ground
                } else {
                    Opaque
                };
                return;
            }
            // Snapshots through v0.21.0 may still have an undispatched OSC.
            OscEsc if b == b'\\' => {
                self.finish_osc(true);
                return;
            }
            OscEsc => self.parser.state = Esc,
            Osc => {
                if wrap::osc_terminator(b as u16) {
                    // Dispatch on ESC and leave the parser ready for the
                    // final backslash or the next escape command.
                    self.finish_osc(b == 27);
                    if b == 27 {
                        self.parser.state = Esc;
                    }
                } else {
                    self.parser.collect(b, OSC_LIMIT);
                }
                return;
            }
            _ => {}
        }
        if b == 27 {
            self.parser.state = Esc;
            return;
        }
        if b < 32 || b == 127 {
            match b {
                7 => {
                    self.events.push(Event::Bell);
                    return;
                }
                8 => self.left(1),
                9 => return self.tab(1, false),
                10..=12 => {
                    if self.ansi & (1 << 20) != 0 {
                        self.cursor.x = self.home_column();
                    }
                    self.line_feed();
                }
                13 => self.cursor.x = self.home_column(),
                _ => return,
            }
            self.cursor.pending = false;
            return;
        }
        match self.parser.state {
            Ground => match b {
                32..=126 => self.print(b as char),
                194..=244 => self.parser.utf.push(b),
                _ => self.print('�'),
            },
            Esc => {
                self.parser.payload.clear();
                self.parser.state = match b {
                    b'[' => Csi,
                    b']' => Osc,
                    b'P' => Dcs,
                    b'_' if self.graphics_host => Apc,
                    b'X' | b'^' | b'_' => Opaque,
                    32..=47 => Intermediate,
                    _ => {
                        self.escape(b);
                        Ground
                    }
                };
            }
            Intermediate => {
                if b >= 48 {
                    self.parser.state = Ground;
                }
            }
            Csi => {
                if (64..=126).contains(&b) {
                    self.parser.state = Ground;
                    if self.parser.payload.len() <= CSI_LIMIT {
                        self.csi(b);
                    }
                } else {
                    self.parser.collect(b, CSI_LIMIT);
                }
            }
            _ => {}
        }
    }

    fn finish_osc(&mut self, st: bool) {
        self.parser.state = State::Ground;
        let data = &self.parser.payload;
        if self.clipboard_host && data.starts_with(b"5522;") {
            let end = if st {
                super::Terminator::St
            } else {
                super::Terminator::Bel
            };
            if let Some(packet) = super::KittyClipboard::parse(&data[5..], end) {
                self.events.push(Event::KittyClipboard(packet));
            }
            return;
        }
        if data.len() > OSC_LIMIT {
            return;
        }
        if let Some(body) = data.strip_prefix(b"7501;") {
            let end = if st {
                osc7501::Terminator::St
            } else {
                osc7501::Terminator::Bel
            };
            if let Ok(msg) = osc7501::decode_body(body, end, osc7501::Direction::ToTerminal) {
                if !self.padded_queries && matches!(msg, osc7501::Message::Query) && body != b"?" {
                    return;
                }
                self.events.push(Event::ProgramStatus(msg, end));
            }
            return;
        }
        let Ok(text) = std::str::from_utf8(data) else {
            return;
        };
        if text.chars().any(|ch| ch.is_control()) {
            return;
        }
        let Some((code, value)) = text.split_once(';') else {
            return;
        };
        let event = match code {
            "0" | "2" => Event::Title(value.to_string()),
            "7" => Event::WorkingDirectory(value.to_string()),
            "52" => {
                let end = if st {
                    super::Terminator::St
                } else {
                    super::Terminator::Bel
                };
                let Some(request) = super::Clipboard::parse(value, end) else {
                    return;
                };
                Event::Clipboard(request)
            }
            "8" => {
                let target = value.to_string();
                self.hyperlink(&target);
                return;
            }
            "133" => {
                let marker = value.to_string();
                self.prompt(&marker);
                Event::Prompt(marker)
            }
            "9" if value.starts_with("4;") => Event::Progress(value[2..].to_string()),
            _ => return,
        };
        self.events.push(event);
    }

    pub(super) fn escape(&mut self, b: u8) {
        match b {
            b'7' => {
                self.saved_valid = true;
                self.saved = self.cursor;
                self.saved_origin = self.origin;
                self.saved_style = self.style;
            }
            b'8' => {
                let visible = self.cursor.visible;
                self.cursor = self.saved;
                self.origin = self.saved_origin;
                self.style = self.saved_style;
                self.cursor.visible = visible;
            }
            b'=' | b'>' => self.set_private(66, b == b'='),
            b'H' => self.tabs[self.cursor.x as usize] = true,
            b'D' => self.line_feed(),
            b'M' if self.cursor.y == self.top
                && wrap::inside_margin(self.cursor.x, self.left_margin, self.right_margin) =>
            {
                self.shift_lines(self.top, 1, true)
            }
            b'M' => self.cursor.y = self.cursor.y.saturating_sub(1),
            b'E' => {
                self.cursor.x = self.home_column();
                self.line_feed();
            }
            b'c' => {
                if self.modes.contains(&2026) {
                    self.events.push(Event::SynchronizedOutput(false));
                }
                let events = self.take_events();
                let clipboard_host = self.clipboard_host;
                let graphics_host = self.graphics_host;
                let limit = self.rasters.as_ref().map(|e| e.data.limit);
                let padded = self.padded_queries;
                let metrics = self.metrics;
                *self = Self::with_budget(self.cols, self.rows, self.budget).unwrap();
                self.clipboard_host = clipboard_host;
                self.graphics_host = graphics_host;
                if let Some(n) = limit {
                    self.set_image_limit(n);
                }
                self.padded_queries = padded;
                self.metrics = metrics;
                self.events = events;
                self.events.push(Event::Reset);
            }
            _ => {}
        }
    }

    fn tab(&mut self, mut count: u16, back: bool) {
        // HT, CHT, and CBT move the cursor without canceling a delayed wrap.
        let home = if self.origin { self.home_column() } else { 0 };
        let limit = wrap::tab_limit(self.cursor.x, home, self.right_margin, back);
        while self.cursor.x != limit && count != 0 {
            if back {
                self.cursor.x -= 1;
            } else {
                self.cursor.x += 1;
            }
            if self.tabs[self.cursor.x as usize] {
                count -= 1;
            }
        }
    }

    fn left(&mut self, mut count: u16) {
        let extended = self.modes.contains(&1045);
        let reverse = self.autowrap && (extended || self.modes.contains(&45));
        if reverse && self.cursor.pending {
            count -= 1;
        }
        self.cursor.pending = false;
        loop {
            let step = wrap::left_step(self.cursor.x, self.home_column(), count);
            self.cursor.x -= step;
            count -= step;
            if count == 0 || !reverse {
                break;
            }
            let y = self.cursor.y;
            if y <= self.top {
                if !extended {
                    break;
                }
                self.cursor.y = self.bottom;
            } else {
                if !extended && !self.grid[y as usize - 1].wrapped {
                    break;
                }
                self.cursor.y -= 1;
            }
            self.cursor.x = self.right_margin;
            count -= 1;
        }
    }

    fn report_position(&mut self, private: bool) {
        let offset = if self.origin { self.top } else { 0 };
        let y = wrap::report_axis(self.cursor.y, offset);
        let x = wrap::report_axis(self.cursor.x, if self.origin { self.left_margin } else { 0 });
        let reply = if private {
            format!("\x1b[?{y};{x};1R")
        } else {
            format!("\x1b[{y};{x}R")
        };
        self.events.push(Event::PtyWrite(reply.into_bytes()));
    }

    fn erase_whole_line(&mut self) {
        let y = self.cursor.y as usize;
        let row = &mut self.grid[y];
        row.cells.reset(self.style.bg);
        row.wrapped = false;
        self.dirty.mark(y);
        self.cursor.pending = false;
    }

    fn csi(&mut self, op: u8) {
        let data = &self.parser.payload;
        match op {
            // A whole-line erase needs no margin arithmetic. With images
            // enabled, the general path also preserves placement pins.
            b'K' if data == b"2" && self.rasters.is_none() => {
                self.erase_whole_line();
                return;
            }
            b'm' if data.starts_with(b">") => {
                self.input.modify_other = data == b">4;2";
                return;
            }
            b'h' | b'l' => return self.mode(op == b'h'),
            b'p' => return self.report_mode(),
            b'c' => return self.attributes(),
            b's' | b'r' if data.starts_with(b"?") => return self.save_modes(op == b'r'),
            b's' if data.is_empty() && !self.modes.contains(&69) => return self.escape(b'7'),
            b'u' if data.is_empty() => return self.escape(b'8'),
            b'u' => return self.keyboard(),
            b'n' if data == b"?6" => return self.report_position(true),
            b'q' if data.ends_with(b" ") => {
                match data.as_slice() {
                    b" " | b"0 " => self.cursor_shape = 2,
                    [n @ b'1'..=b'6', b' '] => self.cursor_shape = n - b'0',
                    _ => {}
                }
                return;
            }
            _ => {}
        }
        let mut args = [0u16; 32];
        let mut colons = 0u32;
        let mut i = 0;
        for &b in data {
            match b {
                b';' if i + 1 < args.len() => i += 1,
                b':' if op == b'm' && i + 1 < args.len() => {
                    colons |= 1 << i;
                    i += 1;
                }
                b'0'..=b'9' => {
                    args[i] = args[i].saturating_mul(10).saturating_add((b - b'0') as u16)
                }
                _ => return,
            }
        }
        // SGR changes only the style. Keep pending wrap intact and skip
        // cursor addressing and margin calculations for color-heavy output.
        if op == b'm' {
            let end = if data.last() == Some(&b':') { i } else { i + 1 };
            self.style.apply(&args[..end], colons);
            return;
        }
        if op == b't' && i == 0 {
            return self.size_report(args[0]);
        }
        // A trailing separator ends the preceding field. Interior empty
        // fields count toward the command's parameter limit.
        let trailing = data.last() == Some(&b';');
        let zero_edit = wrap::zero_edit(op as u16);
        if zero_edit || wrap::single_count(op as u16) {
            if !wrap::edit_parameters(i as u64, trailing) {
                return;
            }
            if zero_edit && !data.is_empty() && args[0] == 0 {
                return;
            }
        }
        if wrap::pair_command(op as u16)
            && !wrap::pair_parameters(i as u64, trailing as u64)
        {
            return;
        }
        // HPR and VPR accept zero displacement and still clear pending wrap.
        let n = if !data.is_empty() && wrap::relative_zero(op as u16) {
            args[0]
        } else {
            args[0].max(1)
        };
        match op {
            b's' if self.modes.contains(&69) && i < 2 => {
                let right = wrap::margin_end(args[1], self.cols);
                if wrap::margin_pair(n, right, self.cols) {
                    assert!(n > 0 && n < right && right <= self.cols);
                    (self.left_margin, self.right_margin) = wrap::margins(n, right, self.cols);
                    self.cursor.x = if self.origin { self.left_margin } else { 0 };
                    self.cursor.y = if self.origin { self.top } else { 0 };
                    self.cursor.pending = false;
                }
                return;
            }
            _ if wrap::tab_command(op as u16) => {
                self.tab(if data.is_empty() { 1 } else { args[0] }, op == b'Z');
                return;
            }
            b'g' if args[0] == 3 => return self.tabs.fill(false),
            b'g' if args[0] == 0 => {
                self.tabs[self.cursor.x as usize] = false;
                return;
            }
            b'b' => {
                if let Some(ch) = self.previous_char {
                    for _ in 0..n {
                        self.print(ch);
                    }
                }
                return;
            },
            b'D' => return self.left(n),
            _ if wrap::edit_lines(op as u16) => {
                if wrap::inside_margin(self.cursor.y, self.top, self.bottom)
                    && wrap::inside_margin(self.cursor.x, self.left_margin, self.right_margin)
                {
                    self.shift_lines(self.cursor.y, n, op == b'L');
                    self.cursor.x = self.home_column();
                    self.cursor.pending = false;
                }
                return;
            }
            b'S' => return self.scroll_up(n),
            b'T' => return self.shift_lines(self.top, n, true),
            _ => {}
        }
        let edge = self.print_edge();
        let home = self.home_column();
        let column = |n: u16| {
            if self.origin {
                wrap::origin_position(n, self.left_margin, self.right_margin)
            } else {
                wrap::origin_position(n, 0, self.cols - 1)
            }
        };
        let c = &mut self.cursor;
        match op {
            _ if wrap::vertical_up(op as u16) => {
                c.y = wrap::move_up(c.y, self.top, n);
                if op == b'F' {
                    c.x = home;
                }
            }
            _ if wrap::vertical_down(op as u16) => {
                let limit = if op == b'e' && !self.origin {
                    self.rows - 1
                } else {
                    wrap::down_limit(c.y, self.bottom, self.rows - 1)
                };
                c.y = wrap::move_forward(c.y, n, limit);
                if op == b'E' {
                    c.x = home;
                }
            }
            _ if wrap::horizontal_forward(op as u16) => c.x = wrap::move_forward(c.x, n, edge),
            _ if wrap::absolute_column(op as u16) => c.x = column(n),
            _ if wrap::absolute_row(op as u16) => {
                c.y = if self.origin {
                    wrap::origin_position(n, self.top, self.bottom)
                } else {
                    wrap::origin_position(n, 0, self.rows - 1)
                };
                if op != b'd' {
                    c.x = column(args[1]);
                }
            }
            b'r' => {
                let bottom = wrap::margin_end(args[1], self.rows);
                if !wrap::margin_pair(n, bottom, self.rows) {
                    return;
                }
                assert!(n > 0 && n < bottom && bottom <= self.rows);
                (self.top, self.bottom) = wrap::margins(n, bottom, self.rows);
                c.x = column(1);
                c.y = if self.origin { self.top } else { 0 };
            }
            _ if wrap::edit_cells(op as u16) => {
                if op != b'X' && !wrap::inside_margin(c.x, self.left_margin, self.right_margin) {
                    return;
                }
                let edge = if op == b'X' { self.cols - 1 } else { edge };
                let y = c.y as usize;
                let last = self.cols as usize - 1;
                // DCH and ECH split a wrapped wide glyph at either half.
                // Its spacer can be in the last row of scrollback.
                if op != b'@' && c.x < 2 && self.grid[y].cells[0].kind == super::CellKind::Wide {
                    let previous = if y == 0 {
                        self.history.back_mut()
                    } else {
                        Some(&mut self.grid[y - 1])
                    };
                    if let Some(prev) = previous {
                        if prev.wrapped && prev.cells[last].kind == super::CellKind::Padding {
                            prev.cells[last] = super::Cell::blank(self.style.bg);
                            if y != 0 {
                                self.dirty.mark(y - 1);
                            }
                        }
                    }
                }
                let row = &mut self.grid[y];
                if op != b'@' && row.wrapped {
                    row.wrapped = false;
                    if row.cells[last].kind == super::CellKind::Padding {
                        row.cells[last] = super::Cell::blank(self.style.bg);
                    }
                }
                // Cut wide pairs at edit boundaries before moving cells. Otherwise
                // deleting a tail and the next head can splice two unrelated glyphs.
                let start = c.x as usize;
                let end = wrap::edit_end(c.x, n, edge) as usize;
                if row.cells[start].kind == super::CellKind::Tail {
                    row.cells[start - 1] = super::Cell::blank(self.style.bg);
                }
                if op == b'P'
                    && end < row.cells.len()
                    && row.cells[end].kind == super::CellKind::Tail
                {
                    row.cells[end] = super::Cell::blank(self.style.bg);
                }
                let rest = &mut row.cells[start..=edge as usize];
                let width = rest.len();
                let count = width.min(n as usize);
                let blank = super::Cell::blank(self.style.bg);
                match op {
                    b'@' => {
                        rest.rotate_right(count);
                        rest[..count].fill(blank);
                    }
                    b'P' => {
                        rest.rotate_left(count);
                        rest[width - count..].fill(blank);
                    }
                    _ => rest[..count].fill(blank),
                }
                row.repair(self.style.bg);
                self.dirty.mark(c.y as usize);
            }
            _ if wrap::erase_request(op as u16, args[0]) => {
                let mode = args[0];
                // EL always visits one row. ED visits a contiguous range
                // that includes the cursor row in either direction.
                let (first, stop) = wrap::erase_lines(c.y, self.rows, mode, op == b'K');
                for y in first..stop {
                    let (start, end) = wrap::erase_span(c.x, self.cols, mode, y == c.y);
                    let row = &mut self.grid[y as usize];
                    if self.rasters.is_some() && row.cells.storage.expanded.get().is_some() {
                        for cell in &mut row.cells[start as usize..end as usize] {
                            let pin = cell.annotation.pin;
                            *cell = super::Cell::blank(self.style.bg);
                            cell.annotation.pin = pin;
                        }
                        row.repair(self.style.bg);
                    } else if wrap::whole_row(start, end, self.cols) {
                        row.cells.reset(self.style.bg);
                    } else if !row.cells.erase(start as usize, end as usize, self.style.bg) {
                        row.cells[start as usize..end as usize]
                            .fill(super::Cell::blank(self.style.bg));
                        row.repair(self.style.bg);
                    }
                    if end == self.cols {
                        row.wrapped = false;
                    }
                    self.dirty.mark(y as usize);
                }
            }
            b'J' if args[0] == 3 => {
                if let Some(row) = self.history.back() {
                    self.grid.continued = row.wrapped;
                }
                self.history.clear();
                if self.primary.is_none() {
                    self.history_added = None;
                    self.grid.spare.clear();
                }
                // ED 3 discards history without moving the live cursor.
                self.prune_images(false);
                return;
            }
            b'n' if args[0] == 6 && i == 0 => return self.report_position(false),
            b'n' if args[0] == 5 && i == 0 => {
                self.events.push(Event::PtyWrite(b"\x1b[0n".to_vec()));
                return;
            }
            _ => return,
        }
        c.pending = wrap::after_csi(c.pending, op).unwrap_or(false);
        if op == b'J' && args[0] == 2 {
            self.prune_images(true);
        }
    }
}

#[cfg(test)]
#[test]
fn ascii_prefix_stops_at_the_first_invalid_lane() {
    for pos in 0..24 {
        for b in 0..=255 {
            let mut input = [b' '; 32];
            input[pos] = b;
            input[pos + 1] = 0xff;
            let expected = if (32..=126).contains(&b) { pos + 1 } else { pos };
            assert_eq!(ascii_len(&input), expected);
        }
    }
}

#[cfg(test)]
#[test]
fn ascii_blocks_match_scalar_scanning_for_shifted_and_partial_slices() {
    let mut input = [b' '; 143];
    for offset in 0..8 {
        for size in [0, 1, 7, 8, 15, 31, 32, 33, 63, 64, 65, 95, 96, 127, 128] {
            let data = &mut input[offset..offset + size];
            data.fill(b'~');
            assert_eq!(ascii_len(data), size);
            assert_eq!(line_prefix(data), size);
            for i in 0..size {
                for byte in [0, 13, 27, 31, 127, 128, 255] {
                    data[i] = byte;
                    assert_eq!(ascii_len(data), i);
                    assert_eq!(line_prefix(data), i);
                }
                data[i] = b' ';
            }
        }
    }
}
