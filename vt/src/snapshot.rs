//! A versioned, little-endian terminal image. The decoder constructs a new
//! terminal and validates it before returning any state to the caller.
use super::*;
use annotations::Pen;
use parser::State;
use std::sync::Arc;

use graphics::kitty::{Command, Engine, Image, Placement};
pub const SNAPSHOT_VERSION: u16 = 6;
const MAGIC: &[u8] = b"RATTYVT\0";
const LIMIT: usize = 128 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotError {
    UnsupportedVersion,
    Invalid,
    TooLarge,
}

// Detect accidental storage damage. Callers supply their own trust policy.
pub(super) fn checksum(bytes: &[u8]) -> u64 {
    let mut value = 0xcbf29ce484222325u64;
    for &byte in bytes {
        value = (value ^ byte as u64).wrapping_mul(0x100000001b3);
    }
    value
}

#[derive(Default)]
struct Writer {
    limit: usize,
    data: Vec<u8>,
    last: Option<Arc<Hyperlink>>,
    raster: bool,
}

impl Writer {
    fn byte(&mut self, n: u8) {
        self.data.push(n);
    }
    fn flag(&mut self, b: bool) {
        self.byte(b as u8);
    }
    fn word(&mut self, n: u16) {
        self.data.extend_from_slice(&n.to_le_bytes());
    }
    fn number(&mut self, n: u32) {
        self.data.extend_from_slice(&n.to_le_bytes());
    }
    fn bytes(&mut self, bytes: &[u8]) {
        self.number(bytes.len() as u32);
        self.data.extend_from_slice(bytes);
    }
    fn string(&mut self, text: &str) {
        self.bytes(text.as_bytes());
    }

    fn style(&mut self, style: Style) {
        for color in [style.fg, style.bg, style.underline_color] {
            match color {
                Color::Default => self.byte(0),
                Color::Indexed(i) => {
                    self.byte(1);
                    self.byte(i);
                }
                Color::Rgb(r, g, b) => self.data.extend_from_slice(&[2, r, g, b]),
            }
        }
        self.word(style.flags);
        self.byte(style.underline);
    }

    fn cursor(&mut self, c: Cursor) {
        self.word(c.x);
        self.word(c.y);
        self.flag(c.pending);
        self.flag(c.visible);
    }

    fn annotation(&mut self, a: &Annotation) {
        self.byte(a.semantic as u8);
        self.byte(a.anchor);
        if self.raster {
            self.number(a.pin);
        }
        match &a.link {
            None => self.byte(0),
            Some(link) if self.last.as_ref() == Some(link) => self.byte(1),
            Some(link) => {
                self.byte(2);
                self.string(&link.uri);
                self.flag(link.id.is_some());
                if let Some(id) = &link.id {
                    self.string(id);
                }
                self.last = Some(link.clone());
            }
        }
    }

    fn row(&mut self, row: &Row) -> Result<(), SnapshotError> {
        self.flag(row.wrapped);
        let cells = &row.cells.storage;
        if let Some(expanded) = cells.expanded.get() {
            self.flag(true);
            for c in expanded {
                self.byte(c.kind as u8);
                self.string(&c.text);
                self.style(c.style);
                self.annotation(&c.annotation);
                if self.data.len() > self.limit {
                    return Err(SnapshotError::TooLarge);
                }
            }
        } else {
            self.flag(false);
            self.byte(cells.palette.len() as u8);
            for &s in &cells.palette {
                self.style(s);
            }
            for &code in &cells.codes {
                self.number(code);
            }
        }
        if self.data.len() > self.limit {
            return Err(SnapshotError::TooLarge);
        }
        Ok(())
    }

    fn screen(&mut self, screen: ScreenRef<'_>) -> Result<(), SnapshotError> {
        self.annotation(&screen.pen.annotation);
        self.flag(screen.pen.clear_eol);
        self.bytes(screen.keys);
        self.cursor(screen.cursor);
        self.cursor(screen.saved);
        self.flag(screen.saved_valid);
        self.style(screen.saved_style);
        self.flag(screen.saved_origin);
        self.flag(screen.autowrap);
        self.flag(screen.grid.continued);
        self.number(screen.history.len() as u32);
        for row in screen.history.iter().chain(&screen.grid.rows) {
            self.row(row)?;
        }
        Ok(())
    }

    fn event(&mut self, event: &Event) -> Result<(), SnapshotError> {
        match event {
            Event::Bell => self.byte(0),
            Event::Reset => self.byte(1),
            Event::Title(s) => {
                self.byte(2);
                self.string(s);
            }
            Event::Progress(s) => {
                self.byte(3);
                self.string(s);
            }
            Event::Prompt(s) => {
                self.byte(4);
                self.string(s);
            }
            Event::WorkingDirectory(s) => {
                self.byte(5);
                self.string(s);
            }
            Event::PtyWrite(data) => {
                self.byte(6);
                self.bytes(data);
            }
            Event::SynchronizedOutput(on) => {
                self.byte(7);
                self.flag(*on);
            }
            Event::ProgramStatus(message, end) => {
                self.byte(8);
                self.bytes(&osc7501::encode(message, *end).map_err(|_| SnapshotError::Invalid)?);
            }
            Event::Graphics(Graphics::Kitty(data)) => {
                self.byte(12);
                self.bytes(data);
            }
            Event::Graphics(Graphics::Sixel(data)) => {
                self.byte(13);
                self.bytes(data);
            }
            Event::Graphics(Graphics::Overflow) => self.byte(14),
            Event::KittyClipboard(packet) => {
                self.byte(11);
                self.bytes(&packet.packet);
                self.flag(packet.end == Terminator::St);
            }
            Event::Clipboard(Clipboard::Read(q)) => {
                self.byte(9);
                self.string(q.targets());
                self.flag(q.terminator == Terminator::St);
            }
            Event::Clipboard(Clipboard::Write { targets, data }) => {
                self.byte(10);
                self.string(targets);
                self.bytes(data);
            }
        }
        Ok(())
    }
}

struct Reader<'a> {
    data: &'a [u8],
    last: Option<Arc<Hyperlink>>,
    raster: bool,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let part = self.data.get(..n)?;
        self.data = &self.data[n..];
        Some(part)
    }
    fn byte(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn flag(&mut self) -> Option<bool> {
        match self.byte()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
    fn word(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }
    fn number(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn bytes(&mut self, max: usize) -> Option<&'a [u8]> {
        let n = self.number()? as usize;
        if !wrap::snapshot_field(n as u64, max as u64, self.data.len() as u64) {
            return None;
        }
        self.take(n)
    }
    fn string(&mut self, max: usize) -> Option<String> {
        Some(std::str::from_utf8(self.bytes(max)?).ok()?.to_string())
    }
    fn color(&mut self) -> Option<Color> {
        Some(match self.byte()? {
            0 => Color::Default,
            1 => Color::Indexed(self.byte()?),
            2 => Color::Rgb(self.byte()?, self.byte()?, self.byte()?),
            _ => return None,
        })
    }
    fn style(&mut self) -> Option<Style> {
        let style = Style {
            fg: self.color()?,
            bg: self.color()?,
            underline_color: self.color()?,
            flags: self.word()?,
            underline: self.byte()?,
        };
        wrap::snapshot_style(style.flags, style.underline as u16).then_some(style)
    }
    fn cursor(&mut self, cols: u16, rows: u16) -> Option<Cursor> {
        let c = Cursor {
            x: self.word()?,
            y: self.word()?,
            pending: self.flag()?,
            visible: self.flag()?,
        };
        wrap::snapshot_cursor(c.x, c.y, cols, rows).then_some(c)
    }
    fn annotation(&mut self) -> Option<Annotation> {
        let semantic = match self.byte()? {
            0 => Semantic::Output,
            1 => Semantic::Input,
            2 => Semantic::Prompt,
            _ => return None,
        };
        let anchor = self.byte()?;
        let pin = if self.raster { self.number()? } else { 0 };
        if !wrap::semantic_anchor(anchor as u16) {
            return None;
        }
        let link = match self.byte()? {
            0 => None,
            1 => Some(self.last.clone()?),
            2 => {
                let uri = self.string(4096)?;
                let id = if self.flag()? {
                    Some(self.string(4096)?)
                } else {
                    None
                };
                self.last = Some(Arc::new(Hyperlink { uri, id }));
                self.last.clone()
            }
            _ => return None,
        };
        Some(Annotation {
            semantic,
            link,
            anchor,
            pin,
        })
    }

    fn row(&mut self, cols: u16) -> Option<Row> {
        let wrapped = self.flag()?;
        let mut cells = Cells::new(cols, Color::Default);
        let mut tail = false;
        if self.flag()? {
            let mut expanded = Vec::with_capacity(cols as usize);
            for x in 0..cols {
                let kind = match self.byte()? {
                    0 => CellKind::Blank,
                    1 => CellKind::Single,
                    2 => CellKind::Wide,
                    3 => CellKind::Tail,
                    4 if wrap::padding_column(x, cols) => CellKind::Padding,
                    _ => return None,
                };
                let text = self.string(128)?;
                if (kind == CellKind::Tail) != tail
                    || text.is_empty() != matches!(kind, CellKind::Tail | CellKind::Padding)
                    || (kind == CellKind::Blank && text != " ")
                {
                    return None;
                }
                tail = kind == CellKind::Wide;
                expanded.push(Cell {
                    kind,
                    text,
                    style: self.style()?,
                    annotation: self.annotation()?,
                });
            }
            cells.storage.expanded.set(expanded).ok()?;
        } else {
            for _ in 0..self.byte()? {
                cells.storage.palette.push(self.style()?);
            }
            let palette_len = cells.storage.palette.len();
            for code in &mut cells.storage.codes {
                *code = self.number()?;
                let cp = *code & 0x1fffff;
                let kind = (*code >> 21) & 7;
                if (*code >> 24) as usize > palette_len
                    || char::from_u32(cp).is_none()
                    || !wrap::compact_cell(kind, cp)
                    || tail != (kind == 2)
                {
                    return None;
                }
                tail = kind == 1;
            }
        }
        if tail {
            return None;
        }
        Some(Row { cells, wrapped })
    }

    fn screen(&mut self, cols: u16, rows: u16, history_limit: usize) -> Option<Screen> {
        let pen = Pen {
            annotation: self.annotation()?,
            clear_eol: self.flag()?,
        };
        if pen.annotation.anchor != 0 {
            return None;
        }
        let keys = self.bytes(8)?.to_vec();
        if !wrap::stack_depth(keys.len() as u64)
            || keys.iter().any(|&n| !wrap::keyboard_mask(n as u16))
        {
            return None;
        }
        let cursor = self.cursor(cols, rows)?;
        let saved = self.cursor(cols, rows)?;
        let saved_valid = self.flag()?;
        let saved_style = self.style()?;
        let saved_origin = self.flag()?;
        let autowrap = self.flag()?;
        let continued = self.flag()?;
        let count = self.number()? as usize;
        if count > history_limit {
            return None;
        }
        let mut history = VecDeque::new();
        for _ in 0..count {
            history.push_back(self.row(cols)?);
        }
        let mut viewport = Vec::new();
        for _ in 0..rows {
            viewport.push(self.row(cols)?);
        }
        let grid = Grid {
            continued,
            rows: viewport,
            first: 0,
            spare: Vec::new(),
        };
        Some(Screen {
            pen,
            keys,
            grid,
            history,
            cursor,
            saved,
            saved_valid,
            saved_style,
            saved_origin,
            autowrap,
        })
    }

    fn target(&mut self) -> Option<String> {
        let s = self.string(1)?;
        matches!(s.as_str(), "c" | "s" | "p").then_some(s)
    }

    fn event(&mut self) -> Option<Event> {
        Some(match self.byte()? {
            0 => Event::Bell,
            1 => Event::Reset,
            2 => Event::Title(self.string(4096)?),
            3 => Event::Progress(self.string(4096)?),
            4 => Event::Prompt(self.string(4096)?),
            5 => Event::WorkingDirectory(self.string(4096)?),
            6 => Event::PtyWrite(self.bytes(65536)?.to_vec()),
            7 => Event::SynchronizedOutput(self.flag()?),
            8 => {
                let (msg, end) =
                    osc7501::decode(self.bytes(4096)?, osc7501::Direction::ToTerminal).ok()?;
                Event::ProgramStatus(msg, end)
            }
            9 => Event::Clipboard(Clipboard::Read(ClipboardQuery {
                targets: self.target()?,
                terminator: if self.flag()? {
                    Terminator::St
                } else {
                    Terminator::Bel
                },
            })),
            12 => Event::Graphics(Graphics::Kitty(self.bytes(4096)?.to_vec())),
            13 => Event::Graphics(Graphics::Sixel(self.bytes(4096)?.to_vec())),
            14 => Event::Graphics(Graphics::Overflow),
            11 => {
                let packet = self.bytes(4092)?;
                let end = if self.flag()? {
                    Terminator::St
                } else {
                    Terminator::Bel
                };
                Event::KittyClipboard(KittyClipboard::parse(packet, end)?)
            }
            10 => Event::Clipboard(Clipboard::Write {
                targets: self.target()?,
                data: self.bytes(4096)?.to_vec(),
            }),
            _ => return None,
        })
    }
}
struct ScreenRef<'a> {
    pen: &'a Pen,
    keys: &'a [u8],
    cursor: Cursor,
    saved: Cursor,
    saved_valid: bool,
    saved_style: Style,
    saved_origin: bool,
    autowrap: bool,
    grid: &'a Grid,
    history: &'a VecDeque<Row>,
}
impl Terminal {
    fn screen_ref(&self) -> ScreenRef<'_> {
        ScreenRef {
            pen: &self.pen,
            keys: &self.keys,
            cursor: self.cursor,
            saved: self.saved,
            saved_valid: self.saved_valid,
            saved_style: self.saved_style,
            saved_origin: self.saved_origin,
            autowrap: self.autowrap,
            grid: &self.grid,
            history: &self.history,
        }
    }
}
impl Screen {
    fn screen_ref(&self) -> ScreenRef<'_> {
        ScreenRef {
            pen: &self.pen,
            keys: &self.keys,
            cursor: self.cursor,
            saved: self.saved,
            saved_valid: self.saved_valid,
            saved_style: self.saved_style,
            saved_origin: self.saved_origin,
            autowrap: self.autowrap,
            grid: &self.grid,
            history: &self.history,
        }
    }
}

impl Terminal {
    /// Drain the ordered event records in snapshot wire format. A failed
    /// encoding leaves the entire queue available for a native consumer.
    pub fn take_event_bytes(&mut self) -> Result<Vec<u8>, SnapshotError> {
        let mut writer = Writer::default();
        for event in &self.events {
            writer.event(event)?;
        }
        self.events.clear();
        Ok(writer.data)
    }

    /// Save the terminal between operations, including pending events and
    /// partially decoded sequences. No host I/O takes place.
    pub fn snapshot(&self) -> Result<Vec<u8>, SnapshotError> {
        self.snapshot_with_limit(LIMIT)
    }

    /// Impose a smaller storage limit, including framing and checksum.
    pub fn snapshot_with_limit(&self, limit: usize) -> Result<Vec<u8>, SnapshotError> {
        self.snapshot_for_reader(SNAPSHOT_VERSION, limit)
    }

    // Earlier formats inferred REP from the cell at the cursor boundary.
    // Reuse their exact bytes only when that inference is lossless.
    fn adjacent_char(&self) -> Option<char> {
        let end = wrap::repeat_source(self.cursor.x, self.cursor.pending as u16) as usize;
        if end == 0 {
            return None;
        }
        let cells = &self.grid[self.cursor.y as usize].cells;
        let mut buf = [0; 4];
        let (kind, text, _) = cells.read(end - 1, &mut buf).unwrap();
        let base = if kind == super::CellKind::Tail && end >= 2 {
            cells.read(end - 2, &mut buf).unwrap().1
        } else if kind == super::CellKind::Single || kind == super::CellKind::Wide {
            text
        } else {
            return None;
        };
        base.chars().next()
    }

    /// The oldest wire format that preserves the current state.
    pub fn snapshot_version(&self) -> u16 {
        if self.previous_char != self.adjacent_char() {
            return 6;
        }
        self.base_version()
    }

    fn base_version(&self) -> u16 {
        match &self.rasters {
            None => 1,
            Some(engine) if engine.data.banks.iter().any(|bank| bank.needs_placement_ids()) => 5,
            Some(engine) if engine.data.banks.iter().any(|bank| {
                bank.images.iter().any(|image| image.completed != 0)
            }) => 4,
            Some(engine) if engine.data.sixel == graphics::SixelDecoder::default() => 2,
            Some(_) => 3,
        }
    }

    /// Save for a peer that reads all formats through max_version. Reject
    /// incompatible state before encoding. Never drop images or reset colors.
    pub fn snapshot_for_reader(
        &self,
        max_version: u16,
        limit: usize,
    ) -> Result<Vec<u8>, SnapshotError> {
        let version = self.snapshot_version();
        if !wrap::snapshot_supported(version, max_version) {
            return Err(SnapshotError::UnsupportedVersion);
        }
        let mut w = Writer {
            limit: wrap::snapshot_limit(limit as u64) as usize,
            raster: self.rasters.is_some(),
            ..Writer::default()
        };
        w.data.extend_from_slice(MAGIC);
        w.word(version);
        // Version 6 prefixes a version 1 through 5 body. A displaced
        // character alone never forces the image stores into the snapshot.
        let version = if version == 6 {
            let base = self.base_version();
            w.word(base);
            w.number(self.previous_char.unwrap_or('\0') as u32);
            base
        } else {
            version
        };
        w.word(self.cols);
        w.word(self.rows);
        w.number(self.budget.lines as u32);
        w.data
            .extend_from_slice(&(self.budget.page_rows as u64).to_le_bytes());
        w.flag(self.budget.adaptive);
        w.flag(self.origin);
        w.word(self.left_margin);
        w.word(self.right_margin);
        w.word(self.top);
        w.word(self.bottom);
        w.byte(self.cursor_shape);
        w.style(self.style);
        w.flag(self.metrics.is_some());
        if let Some((x, y, host_cols)) = self.metrics {
            w.number(x);
            w.number(y);
            w.word(host_cols);
        }
        w.flag(self.clipboard_host);
        w.flag(self.graphics_host);
        w.flag(self.padded_queries);
        w.number(self.ansi);
        w.byte(self.modes.len() as u8);
        for &id in &self.modes {
            w.word(id);
        }
        w.byte(self.saved_modes.len() as u8);
        for &(id, on) in &self.saved_modes {
            w.word(id);
            w.flag(on);
        }
        w.word(self.input.tracking);
        w.word(self.input.format);
        w.flag(self.input.modify_other);
        for &b in &self.tabs {
            w.flag(b);
        }
        for y in 0..self.rows {
            w.flag(self.dirty.contains(y));
        }
        w.byte(self.parser.state as u8);
        w.bytes(&self.parser.payload);
        w.bytes(&self.parser.utf);
        w.word(self.events.len() as u16);
        for event in &self.events {
            w.event(event)?;
        }
        w.flag(self.is_alternate());
        w.screen(self.screen_ref())?;
        w.flag(self.primary.is_some() || self.inactive_alt.is_some());
        if let Some(screen) = self.primary.as_ref().or(self.inactive_alt.as_ref()) {
            w.screen(screen.screen_ref())?;
        }
        if let Some(e) = &self.rasters {
            w.engine(e)?;
            if version >= 3 {
                for color in &e.data.sixel.0 {
                    w.data.extend_from_slice(&color[..3]);
                }
            }
            if version >= 4 {
                for bank in &e.data.banks {
                    for image in &bank.images {
                        w.number(image.completed);
                    }
                }
            }
            if version >= 5 {
                for bank in &e.data.banks {
                    w.number(bank.next_placement);
                    for p in &bank.placements {
                        w.number(p.internal);
                        w.number(p.parent_internal);
                    }
                }
            }
        }
        if !wrap::snapshot_footer(w.data.len() as u64, w.limit as u64) {
            return Err(SnapshotError::TooLarge);
        }
        let sum = checksum(&w.data);
        w.data.extend_from_slice(&sum.to_le_bytes());
        Ok(w.data)
    }

    /// Restore a trusted terminal image. Restored replies remain queued
    /// until the host drains them. Repaint the destination surface once.
    pub fn restore(image: &[u8]) -> Result<Self, SnapshotError> {
        Self::restore_with_limit(image, LIMIT)
    }

    /// Read a Ratty image with libghostty-vt 1.0.0's pending-wrap rule.
    /// A tab can move the cursor off the last column while leaving a wrap
    /// pending. This option discards that wrap on active and saved cursors.
    /// Use restore_with_limit for uninterrupted Ratty behavior.
    pub fn restore_with_ghostty_wrap(image: &[u8], limit: usize) -> Result<Self, SnapshotError> {
        let mut t = Self::restore_with_limit(image, limit)?;
        let normalize = |c: &mut Cursor| {
            c.pending = wrap::restore_wrap(c.x, t.cols, c.pending as u16);
        };
        normalize(&mut t.cursor);
        normalize(&mut t.saved);
        for screen in t.primary.iter_mut().chain(t.inactive_alt.as_mut()) {
            normalize(&mut screen.cursor);
            normalize(&mut screen.saved);
        }
        Ok(t)
    }

    /// Reject inputs above the host's limit before processing the header.
    pub fn restore_with_limit(image: &[u8], limit: usize) -> Result<Self, SnapshotError> {
        if image.len() > wrap::snapshot_limit(limit as u64) as usize {
            return Err(SnapshotError::TooLarge);
        }
        let body = wrap::snapshot_body(image.len() as u64) as usize;
        if body == 0 || !image.starts_with(MAGIC) {
            return Err(SnapshotError::Invalid);
        }
        let version = u16::from_le_bytes([image[8], image[9]]);
        if !wrap::snapshot_supported(version, SNAPSHOT_VERSION) {
            return Err(SnapshotError::UnsupportedVersion);
        }
        let (frame, sum) = image.split_at(body);
        if checksum(frame).to_le_bytes() != sum {
            return Err(SnapshotError::Invalid);
        }
        let mut reader = Reader {
            data: &frame[10..],
            raster: version >= 2,
            last: None,
        };
        if version == 6 {
            let base = reader.word().ok_or(SnapshotError::Invalid)?;
            if !wrap::snapshot_base(base) {
                return Err(SnapshotError::Invalid);
            }
            let cp = reader.number().ok_or(SnapshotError::Invalid)?;
            let previous = if cp == 0 {
                None
            } else if wrap::repeat_scalar(cp) {
                Some(char::from_u32(cp).ok_or(SnapshotError::Invalid)?)
            } else {
                return Err(SnapshotError::Invalid);
            };
            reader.raster = base >= 2;
            let mut term = reader.terminal(base).ok_or(SnapshotError::Invalid)?;
            term.previous_char = previous;
            return Ok(term);
        }
        let mut term = reader.terminal(version).ok_or(SnapshotError::Invalid)?;
        term.previous_char = term.adjacent_char();
        Ok(term)
    }
}

impl Reader<'_> {
    fn terminal(&mut self, version: u16) -> Option<Terminal> {
        let cols = self.word()?;
        let rows = self.word()?;
        let lines = self.number()? as usize;
        let page = usize::try_from(u64::from_le_bytes(self.take(8)?.try_into().ok()?)).ok()?;
        let budget = if self.flag()? {
            HistoryBudget::ghostty(lines, cols)
        } else {
            HistoryBudget::fixed(lines, page, cols)
        };
        if !budget.fits(rows) || budget.page_rows != page {
            return None;
        }
        let origin = self.flag()?;
        let left_margin = self.word()?;
        let right_margin = self.word()?;
        if !wrap::snapshot_columns(left_margin, right_margin, cols) {
            return None;
        }
        let top = self.word()?;
        let bottom = self.word()?;
        let cursor_shape = self.byte()?;
        if !wrap::snapshot_margins(top, bottom, rows) || !wrap::cursor_shape(cursor_shape as u16) {
            return None;
        }
        let style = self.style()?;
        let metrics = if self.flag()? {
            let m = (self.number()?, self.number()?, self.word()?);
            if m.2 == 0 {
                return None;
            }
            Some(m)
        } else {
            None
        };
        let clipboard_host = self.flag()?;
        let graphics_host = self.flag()?;
        let padded_queries = self.flag()?;
        let ansi = self.number()?;
        if ansi & !((1 << 2) | (1 << 4) | (1 << 12) | (1 << 20)) != 0 {
            return None;
        }
        let mut modes = Vec::new();
        for _ in 0..self.byte()? {
            let id = self.word()?;
            if !query::PRIVATE.contains(&id) || modes.contains(&id) {
                return None;
            }
            modes.push(id);
        }
        if !wrap::horizontal_state(left_margin, right_margin, cols, modes.contains(&69)) {
            return None;
        }
        let mut saved_modes = Vec::new();
        for _ in 0..self.byte()? {
            let id = self.word()?;
            if (!query::PRIVATE.contains(&id) && !wrap::dedicated_mode(id))
                || saved_modes.iter().any(|&(n, _)| n == id)
            {
                return None;
            }
            saved_modes.push((id, self.flag()?));
        }
        let input = input::InputModes {
            tracking: self.word()?,
            format: self.word()?,
            modify_other: self.flag()?,
        };
        if !wrap::tracking_mode(input.tracking) || !wrap::mouse_format(input.format) {
            return None;
        }
        let mut tabs = Vec::new();
        for _ in 0..cols {
            tabs.push(self.flag()?);
        }
        let mut dirty = super::Damage::empty(rows);
        for y in 0..rows {
            if self.flag()? {
                dirty.mark(y as usize);
            }
        }
        let state = *[
            State::Ground,
            State::Esc,
            State::Intermediate,
            State::Csi,
            State::Osc,
            State::OscEsc,
            State::Dcs,
            State::Opaque,
            State::OpaqueEsc,
            State::Apc,
            State::KittyEsc,
            State::SixelEsc,
        ]
        .get(self.byte()? as usize)?;
        let payload = self
            .bytes(wrap::parser_capacity(self.raster) as usize)?
            .to_vec();
        if (state == State::KittyEsc && !payload.starts_with(b"G"))
            || (state == State::SixelEsc && !parser::sixel(&payload))
        {
            return None;
        }
        let utf = self.bytes(3)?.to_vec();
        if !utf.is_empty()
            && (state != State::Ground
                || !std::str::from_utf8(&utf)
                    .is_err_and(|e| e.valid_up_to() == 0 && e.error_len().is_none()))
        {
            return None;
        }
        let parser = parser::Parser {
            state,
            payload,
            utf,
        };
        let mut events = Vec::new();
        let count = self.word()?;
        if !wrap::queue_fits(count as u64, 0) {
            return None;
        }
        for _ in 0..count {
            events.push(self.event()?);
        }
        let alt = self.flag()?;
        let Screen {
            pen,
            keys,
            grid,
            history,
            cursor,
            saved,
            saved_style,
            saved_origin,
            saved_valid,
            autowrap,
        } = self.screen(cols, rows, if alt { 0 } else { budget.limit() })?;
        let mut primary = None;
        let mut inactive_alt = None;
        if self.flag()? {
            if alt {
                primary = Some(Box::new(self.screen(cols, rows, budget.limit())?));
            } else {
                inactive_alt = Some(Box::new(self.screen(cols, rows, 0)?));
            }
        } else if alt {
            return None;
        }
        let rasters = if self.raster {
            let mut engine = self.engine()?;
            if version >= 3 {
                for color in &mut engine.data.sixel.0 {
                    color[..3].copy_from_slice(self.take(3)?);
                }
            }
            if version >= 4 {
                for bank in &mut engine.data.banks {
                    for image in &mut bank.images {
                        image.completed = self.number()?;
                    }
                }
            }
            if version >= 5 {
                for bank in &mut engine.data.banks {
                    bank.next_placement = self.number()?;
                    let mut keys = std::collections::BTreeSet::new();
                    for p in &mut bank.placements {
                        p.internal = self.number()?;
                        p.parent_internal = self.number()?;
                        if !wrap::internal_key(p.internal, p.cmd.get(b'p'), p.cmd.0.is_empty())
                            || !wrap::parent_key(p.parent_internal, p.cmd.get(b'P'), p.cmd.get(b'Q'))
                            || !keys.insert(p.key())
                        {
                            return None;
                        }
                    }
                    for p in &bank.placements {
                        if p.cmd.get(b'P') != 0 && !keys.contains(&p.parent()) {
                            return None;
                        }
                    }
                }
            }
            Some(engine)
        } else {
            None
        };
        if !self.data.is_empty() {
            return None;
        }
        Some(Terminal {
            cols,
            rows,
            origin,
            left_margin,
            right_margin,
            top,
            bottom,
            cursor_shape,
            style,
            metrics,
            clipboard_host,
            graphics_host,
            rasters,
            padded_queries,
            ansi,
            modes,
            saved_modes,
            input,
            tabs,
            dirty,
            parser,
            events,
            pen,
            keys,
            grid,
            history,
            cursor,
            saved,
            saved_style,
            saved_origin,
            saved_valid,
            autowrap,
            budget,
            primary,
            inactive_alt,
            previous_char: None,
            history_added: None,
        })
    }
}

impl Writer {
    fn command(&mut self, c: &Command) {
        self.byte(c.0.len() as u8);
        for &(key, value) in &c.0 {
            self.byte(key);
            self.number(value as u32);
        }
    }

    fn engine(&mut self, e: &Engine) -> Result<(), SnapshotError> {
        self.number(e.data.limit as u32);
        for b in &e.data.banks {
            self.number(b.next);
            self.number(b.pin);
            self.flag(b.pending.is_some());
            if let Some((cmd, bytes)) = &b.pending {
                self.command(cmd);
                self.bytes(bytes);
            }
            self.word(b.images.len() as u16);
            for img in &b.images {
                self.number(img.id);
                self.number(img.number);
                self.number(img.bitmap().width());
                self.number(img.bitmap().height());
                self.word(img.frames.len() as u16);
                self.word(img.current as u16);
                self.byte(img.state);
                self.number(img.elapsed);
                self.number(img.loops);
                for (bitmap, gap) in &img.frames {
                    self.number(*gap);
                    if !wrap::snapshot_fits(
                        self.data.len() as u64,
                        bitmap.pixels().len() as u64,
                        self.limit as u64,
                    ) {
                        return Err(SnapshotError::TooLarge);
                    }
                    self.bytes(bitmap.pixels());
                }
            }
            self.word(b.placements.len() as u16);
            for p in &b.placements {
                self.number(p.image);
                self.number(p.pin);
                self.command(&p.cmd);
            }
        }
        Ok(())
    }
}

impl Reader<'_> {
    fn command(&mut self) -> Option<Command> {
        let mut c = Command::default();
        for _ in 0..self.byte()? {
            let k = self.byte()?;
            let n = self.number()?;
            if !wrap::command_key(k as u16) || c.0.iter().any(|(key, _)| *key == k) {
                return None;
            }
            c.set(
                k,
                if wrap::signed_key(k as u16) {
                    n as i32 as i64
                } else {
                    n as i64
                },
            );
        }
        Some(c)
    }
    fn engine(&mut self) -> Option<Engine> {
        let limit = self.number()? as usize;
        if !wrap::image_limit(limit as u64, graphics::MAX_BYTES as u64) {
            return None;
        }
        let mut e = Engine::new(limit);
        for bank in &mut e.data.banks {
            bank.next = self.number()?;
            bank.pin = self.number()?;
            if self.flag()? {
                bank.pending = Some((self.command()?, self.bytes(graphics::MAX_BYTES)?.to_vec()));
            }
            let mut remaining = limit;
            let count = self.word()?;
            if !wrap::bank_images(count) {
                return None;
            }
            for _ in 0..count {
                let id = self.number()?;
                if id == 0 || bank.image(id).is_some() {
                    return None;
                }
                let number = self.number()?;
                let (w, h) = (self.number()?, self.number()?);
                let len = self.word()? as usize;
                let current = self.word()? as usize;
                let state = self.byte()?;
                if !wrap::snapshot_frame(current as u64, len as u64) || !wrap::playback_state(state as u32) {
                    return None;
                }
                let elapsed = self.number()?;
                let loops = self.number()?;
                let mut frames = Vec::new();
                for _ in 0..len {
                    let gap = self.number()?;
                    let bitmap =
                        graphics::Bitmap::from_raw(w, h, 4, self.bytes(remaining)?, remaining)?;
                    remaining -= bitmap.pixels().len();
                    frames.push((bitmap, gap));
                }
                bank.images.push(Image {
                    id,
                    number,
                    frames,
                    current,
                    elapsed,
                    state,
                    loops,
                    completed: 0,
                });
            }
            let count = self.word()?;
            if !wrap::bank_placements(count as u64) {
                return None;
            }
            for _ in 0..count {
                let image = self.number()?;
                bank.image(image)?;
                let pin = self.number()?;
                let cmd = self.command()?;
                // Versions 2 through 4 stored only wire IDs. Reconstruct the
                // dense sequence in insertion order until a v5 suffix overrides it.
                let internal = bank.allocate_placement(&cmd);
                let parent_internal = if wrap::automatic_parent(cmd.get(b'P'), cmd.get(b'Q')) {
                    bank.placements.iter()
                        .find(|p| p.image == cmd.get(b'P') && p.cmd.get(b'p') == 0)
                        .map_or(0, |p| p.internal)
                } else {
                    0
                };
                bank.placements.push(Placement { image, pin, cmd, internal, parent_internal });
            }
        }
        Some(e)
    }
}
