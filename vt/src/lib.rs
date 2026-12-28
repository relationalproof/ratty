//! A terminal owns one ordered output stream and its visible grid.
use std::collections::VecDeque;

pub use osc7501::{Message, Terminator};
mod annotations;
pub use annotations::{Annotation, Hyperlink, Semantic};
mod cells;
mod damage;
use damage::Damage;
pub mod clipboard;
pub use cells::Cells;
pub use clipboard::{Clipboard, ClipboardQuery, KittyClipboard, KittyOperation};
#[cfg(test)]
mod breaks;
mod glyph;
pub use glyph::codepoint_width;
mod grapheme;
pub mod graphics;
mod history;
pub mod input;
mod keyboard;
mod keys;
use history::HistoryBudget;
mod properties;
pub use grapheme::GraphemeState;
mod parser;
mod query;
mod resize;
mod snapshot;
pub use snapshot::{SNAPSHOT_VERSION, SnapshotError};
mod style;
mod tables;
mod text;
pub use style::{Color, Style};
pub use text::{Search, Selection, SelectionOrder, TextPoint};

/// Events are owned and ordered. Only the live PTY owner should send replies.
#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    Bell,
    Clipboard(Clipboard),
    KittyClipboard(KittyClipboard),
    /// Complete APC G or Sixel DCS body, including its command prefix.
    Graphics(Graphics),
    Title(String),
    WorkingDirectory(String),
    Prompt(String),
    Progress(String),
    /// The host answers queries using the original terminator and its own capabilities.
    ProgramStatus(Message, Terminator),
    SynchronizedOutput(bool),
    PtyWrite(Vec<u8>),
    Reset,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Graphics {
    Kitty(Vec<u8>),
    Sixel(Vec<u8>),
    /// Drop any pending multipart transfer after an oversized packet.
    Overflow,
}

const MAX_CELLS: usize = 1_048_576;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    /// Coordinates are zero-based, including when a wrap is pending.
    pub x: u16,
    pub y: u16,
    /// The next printable glyph starts on the next row if no command cancels the wrap.
    pub pending: bool,
    pub visible: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellKind {
    Blank,
    Single,
    Wide,
    Tail,
    Padding,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    pub annotation: Annotation,
    pub kind: CellKind,
    pub text: String,
    pub style: Style,
}

impl Cell {
    fn blank(bg: Color) -> Self {
        Self {
            annotation: Annotation::default(),
            kind: CellKind::Blank,
            text: " ".to_string(),
            style: Style {
                bg,
                ..Style::plain()
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub cells: Cells,
    /// True when the next row continues this logical line.
    pub wrapped: bool,
}

// A compact unstyled row that passed the trim check is already blank.
// Scrollback victims and styled or expanded rows need a reset before reuse.
#[derive(Debug, PartialEq, Eq)]
struct SpareRow {
    row: Row,
    blank: bool,
}

impl Row {
    fn new(cols: u16, bg: Color) -> Self {
        Self {
            cells: Cells::new(cols, bg),
            wrapped: false,
        }
    }
}

// Full-screen scrolls only move the logical origin. Restore physical order
// once per feed so callers can still borrow one contiguous viewport slice.
#[derive(Debug, PartialEq, Eq)]
struct Grid {
    // The oldest retained row may start partway through a soft-wrapped line.
    continued: bool,
    rows: Vec<Row>,
    first: usize,
    spare: Vec<SpareRow>,
}

impl Grid {
    fn new(cols: u16, rows: u16) -> Self {
        Self {
            rows: vec![Row::new(cols, Color::Default); rows as usize],
            continued: false,
            first: 0,
            spare: Vec::new(),
        }
    }

    fn offset(&self, y: usize) -> usize {
        let i = self.first + y;
        if i >= self.rows.len() {
            i - self.rows.len()
        } else {
            i
        }
    }

    fn scroll(&mut self) {
        assert!(self.first < self.rows.len());
        self.first = wrap::advance_origin(self.first as u64, self.rows.len() as u64) as usize;
    }

    fn align(&mut self) {
        if self.first != 0 {
            self.rows.rotate_left(self.first);
            self.first = 0;
        }
    }
}

impl std::ops::Index<usize> for Grid {
    type Output = Row;
    fn index(&self, y: usize) -> &Row {
        &self.rows[self.offset(y)]
    }
}

impl std::ops::IndexMut<usize> for Grid {
    fn index_mut(&mut self, y: usize) -> &mut Row {
        let i = self.offset(y);
        &mut self.rows[i]
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Screen {
    pen: annotations::Pen,
    saved_valid: bool,
    keys: Vec<u8>,
    grid: Grid,
    history: VecDeque<Row>,
    cursor: Cursor,
    saved: Cursor,
    saved_style: Style,
    saved_origin: bool,
    autowrap: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Terminal {
    pen: annotations::Pen,
    primary: Option<Screen>,
    inactive_alt: Option<Box<Screen>>,
    metrics: Option<(u32, u32, u16)>,
    origin: bool,
    saved_origin: bool,
    left_margin: u16,
    right_margin: u16,
    top: u16,
    bottom: u16,
    autowrap: bool,
    cursor_shape: u8,
    modes: Vec<u16>,
    ansi: u32,
    saved_modes: Vec<(u16, bool)>,
    tabs: Vec<bool>,
    input: input::InputModes,
    clipboard_host: bool,
    graphics_host: bool,
    rasters: Option<Box<graphics::kitty::Engine>>,
    padded_queries: bool,
    parser: parser::Parser,
    previous_char: Option<char>,
    events: Vec<Event>,
    saved_valid: bool,
    saved: Cursor,
    style: Style,
    saved_style: Style,
    cols: u16,
    rows: u16,
    cursor: Cursor,
    keys: Vec<u8>,
    grid: Grid,
    history: VecDeque<Row>,
    budget: HistoryBudget,
    history_added: Option<usize>,
    dirty: Damage,
}

impl Terminal {
    /// Reject empty grids and excessive combined viewport and history budgets.
    pub fn new(cols: u16, rows: u16, history_lines: usize) -> Option<Self> {
        Self::with_history_pages(cols, rows, history_lines, 1)
    }

    /// Evict entire pages of physical rows. A nonzero history budget allows
    /// at least one page. Use a page size of one for an exact row limit.
    pub fn with_history_pages(
        cols: u16,
        rows: u16,
        history_lines: usize,
        page_rows: usize,
    ) -> Option<Self> {
        Self::with_budget(cols, rows, HistoryBudget::fixed(history_lines, page_rows))
    }

    /// Follow the standard page layout of libghostty-vt 1.0.0 on x86-64 Linux.
    /// A nonzero budget always permits one page at the current column count.
    pub fn with_ghostty_history(cols: u16, rows: u16, history_lines: usize) -> Option<Self> {
        Self::with_budget(cols, rows, HistoryBudget::ghostty(history_lines, cols))
    }

    fn with_budget(cols: u16, rows: u16, budget: HistoryBudget) -> Option<Self> {
        if !budget.fits(cols, rows) {
            return None;
        }
        Some(Self {
            pen: annotations::Pen::default(),
            primary: None,
            inactive_alt: None,
            metrics: None,
            origin: false,
            saved_valid: false,
            saved_origin: false,
            left_margin: 0,
            right_margin: cols - 1,
            top: 0,
            bottom: rows - 1,
            autowrap: true,
            cursor_shape: 2,
            ansi: 1 << 12,
            saved_modes: Vec::new(),
            tabs: (0..cols).map(|x| x % 8 == 0).collect(),
            modes: vec![1007, 1035, 1036, 2027],
            input: input::InputModes::default(),
            keys: vec![0],
            clipboard_host: false,
            graphics_host: false,
            rasters: None,
            padded_queries: false,
            parser: parser::Parser::new(),
            previous_char: None,
            events: Vec::new(),
            style: Style::plain(),
            saved_style: Style::plain(),
            saved: Cursor {
                x: 0,
                y: 0,
                pending: false,
                visible: true,
            },
            cols,
            rows,
            budget,
            history_added: None,
            cursor: Cursor {
                x: 0,
                y: 0,
                pending: false,
                visible: true,
            },
            grid: Grid::new(cols, rows),
            history: VecDeque::new(),
            dirty: Damage::full(rows),
        })
    }

    /// Accept whitespace around OSC 7501 queries as allowed by the shared codec.
    /// The default follows libghostty-vt and accepts only a bare question mark.
    pub fn set_padded_queries(&mut self, enabled: bool) {
        self.padded_queries = enabled;
    }

    pub fn cursor(&self) -> Cursor {
        self.cursor
    }
    pub fn viewport(&self) -> &[Row] {
        &self.grid.rows
    }

    /// Borrow primary history (oldest first) and the primary viewport, even
    /// while the alternate screen is active. This does not consume damage.
    pub fn primary_screen(&self) -> (&VecDeque<Row>, &[Row]) {
        match &self.primary {
            Some(screen) => (&screen.history, &screen.grid.rows),
            None => (self.history(), self.viewport()),
        }
    }

    /// Consume a prefix as in feed, reporting physical rows appended to primary
    /// history even when earlier rows were evicted. A reset, primary history
    /// clear or grid size change invalidates the anchor and returns None.
    pub fn feed_with_history(&mut self, bytes: &[u8]) -> (usize, Option<usize>) {
        self.feed_with_images_and_history(bytes, &[])
    }

    /// Like feed_with_history, with authorized image sources for this prefix.
    pub fn feed_with_images_and_history(
        &mut self,
        bytes: &[u8],
        sources: &[graphics::Source<'_>],
    ) -> (usize, Option<usize>) {
        self.history_added = Some(0);
        let consumed = self.feed_with_images(bytes, sources);
        (consumed, self.history_added.take())
    }

    /// Oldest row first. The alternate buffer has no scrollback.
    pub fn history(&self) -> &VecDeque<Row> {
        &self.history
    }

    /// Row damage only. Renderers track cursor changes independently.
    pub fn take_dirty_rows(&mut self) -> Vec<u16> {
        let mut rows = Vec::new();
        self.visit_dirty_rows(|y| rows.push(y));
        rows
    }

    /// Consume row damage from top to bottom without allocating a list.
    /// The callback receives each changed row once, including after a resize.
    pub fn visit_dirty_rows(&mut self, visit: impl FnMut(u16)) {
        self.dirty.visit(visit);
    }

    /// Preserve physical line breaks and omit trailing spaces on each row.
    pub fn plain_text(&self) -> String {
        let mut result = String::new();
        for (i, row) in self.grid.rows.iter().enumerate() {
            if i != 0 {
                result.push('\n');
            }
            let mut line = String::new();
            row.cells.visit(|_, text, _| line.push_str(text));
            result.push_str(line.trim_end_matches(' '));
        }
        result
    }

    pub fn is_alternate(&self) -> bool {
        self.primary.is_some()
    }

    // The current cursor and pen cross the screen boundary. Saved
    // cursors, keyboard stacks, grids, and history belong to each screen.
    fn switch_screen(&mut self, next: Screen) -> Screen {
        // A switch can hide a scrolled grid before feed aligns its rows.
        // Both retained screens must be stored in logical order.
        self.grid.align();
        let old = Screen {
            pen: std::mem::replace(&mut self.pen, next.pen),
            keys: std::mem::replace(&mut self.keys, next.keys),
            grid: std::mem::replace(&mut self.grid, next.grid),
            history: std::mem::replace(&mut self.history, next.history),
            cursor: self.cursor,
            saved: std::mem::replace(&mut self.saved, next.saved),
            saved_valid: std::mem::replace(&mut self.saved_valid, next.saved_valid),
            saved_style: std::mem::replace(&mut self.saved_style, next.saved_style),
            saved_origin: std::mem::replace(&mut self.saved_origin, next.saved_origin),
            autowrap: self.autowrap,
        };
        // The cursor carries a delayed wrap through an ordinary switch.
        self.dirty.reset(self.rows);
        old
    }

    fn alternate(&mut self, mode: u16, on: bool) {
        if mode == 1049 && on {
            self.escape(b'7');
        }
        if (on && mode == 1049) || (!on && mode == 1047 && self.is_alternate()) {
            if let Some(engine) = &mut self.rasters {
                engine.banks[1].clear_screen();
            }
        }
        if (!on && mode == 1047 || on && mode == 1049) && self.is_alternate() {
            self.cursor.pending = false;
            for row in &mut self.grid.rows {
                row.wrapped = false;
                row.cells.reset(Color::Default);
            }
            self.dirty.reset(self.rows);
        }
        if on && !self.is_alternate() {
            let mut alt = self
                .inactive_alt
                .take()
                .map(|alt| *alt)
                .unwrap_or_else(|| Screen {
                    pen: annotations::Pen::default(),
                    keys: vec![0],
                    grid: Grid::new(self.cols, self.rows),
                    history: VecDeque::new(),
                    cursor: self.cursor,
                    saved: Cursor {
                        x: 0,
                        y: 0,
                        pending: false,
                        visible: true,
                    },
                    saved_valid: false,
                    saved_style: Style::plain(),
                    saved_origin: false,
                    autowrap: true,
                });
            if mode == 1049 {
                for row in &mut alt.grid.rows {
                    row.cells.reset(Color::Default);
                    row.wrapped = false;
                }
            }
            self.primary = Some(self.switch_screen(alt));
        } else if !on {
            if let Some(old) = self.primary.take() {
                // DECAWM remains live across screen changes. The hidden screen
                // retains its entry value only for reflow while inactive.
                self.inactive_alt = Some(Box::new(self.switch_screen(old)));
            }
            if mode == 1049 {
                self.escape(b'8');
            }
        }
    }

    fn home_column(&self) -> u16 {
        if self.cursor.x < self.left_margin {
            0
        } else {
            self.left_margin
        }
    }

    fn print_edge(&self) -> u16 {
        if self.cursor.x > self.right_margin {
            self.cols - 1
        } else {
            self.right_margin
        }
    }

    fn partial_width(&self) -> bool {
        self.left_margin != 0 || self.right_margin + 1 != self.cols
    }

    fn line_feed(&mut self) {
        if self.pen.clear_eol {
            self.pen.clear_eol = false;
            self.pen.annotation.semantic = Semantic::Output;
        }
        let inside = (self.left_margin..=self.right_margin).contains(&self.cursor.x);
        assert!(self.cursor.y < self.rows && self.bottom < self.rows);
        let (y, scroll, pending) = wrap::line_step(self.cursor.y, self.rows, self.bottom, inside);
        self.cursor.y = y;
        self.cursor.pending = pending;
        if scroll {
            self.scroll_up(1);
        }
    }

    // A full-width region starting at row zero appends to primary
    // history even when the bottom margin leaves a fixed footer.
    fn scroll_up(&mut self, count: u16) {
        if self.top != 0 || self.partial_width() {
            self.shift_lines(self.top, count, false);
            return;
        }
        let end = self.bottom as usize + 1;
        let moved = wrap::scroll_count(count, self.bottom) as usize;
        let limit = if self.is_alternate() { 0 } else { self.budget.limit() };
        if wrap::full_region(self.top, self.bottom, self.rows) {
            for _ in 0..moved {
                self.grid.scroll();
                let slot = self.grid.offset(self.bottom as usize);
                if limit == 0 {
                    self.grid.continued = self.grid.rows[slot].wrapped;
                }
                self.replace_scrolled_row(slot, limit);
            }
        } else {
            // Rotate once for a multi-row SU and archive the displaced
            // rows in order. Keep the footer at its original position.
            self.grid.align();
            self.grid.rows[..end].rotate_left(moved);
            for slot in end - moved..end {
                self.replace_scrolled_row(slot, limit);
            }
        }
        self.dirty.mark_range(0, self.bottom);
    }

    fn replace_scrolled_row(&mut self, slot: usize, limit: usize) {
        if limit != 0 {
            self.archive_scrolled_row(slot, limit);
        }
        let row = &mut self.grid.rows[slot];
        row.cells.reset(self.style.bg);
        row.wrapped = false;
    }

    // The old top row now occupies the bottom slot. Preserve it before
    // either the ordinary scroll or the ASCII writer fills the replacement.
    #[inline(always)]
    fn archive_scrolled_row(&mut self, bottom: usize, limit: usize) {
        let replacement = if let Some(spare) = self.grid.spare.pop() {
            debug_assert!(self.history.len() < limit);
            spare.row
        } else if self.history.len() == limit {
            self.recycle_archive_page(limit)
        } else {
            Row::new(self.cols, Color::Default)
        };
        let row = &mut self.grid.rows[bottom];
        wrap::archive_row(&mut self.history, row, replacement);
        if let Some(count) = &mut self.history_added {
            *count += 1;
        }
    }

    // Keep whole-page eviction separate from the common one-row transfer.
    #[inline(never)]
    fn recycle_archive_page(&mut self, limit: usize) -> Row {
        // Use the last evicted row immediately and move the earlier
        // rows to the spare pool in chronological order.
        let page = self.budget.page_rows as u64;
        let capacity = limit as u64;
        assert!(page > 0 && page <= capacity);
        let (remaining, spare) = wrap::recycle_page(capacity, page);
        self.grid.spare.extend(
            self.history.drain(..spare as usize).map(|row| SpareRow { row, blank: false }),
        );
        let last = self.history.pop_front().unwrap();
        self.grid.continued = last.wrapped;
        debug_assert_eq!(self.history.len() + 1, remaining as usize);
        last
    }

    // IL, DL, RI, and SD discard displaced lines even when editing row zero.
    fn shift_lines(&mut self, top: u16, count: u16, down: bool) {
        self.grid.align();
        let partial = self.partial_width();
        let rows = &mut self.grid.rows[top as usize..=self.bottom as usize];
        let n = rows.len().min(count as usize);
        if partial {
            // Move only the rectangle. Repair pairs crossing either edge.
            let left = self.left_margin as usize;
            let end = self.right_margin as usize + 1;
            for offset in 0..rows.len() {
                let dst = if down {
                    rows.len() - offset - 1
                } else {
                    offset
                };
                let src = if down {
                    dst.checked_sub(n)
                } else {
                    (dst + n < rows.len()).then_some(dst + n)
                };
                if let Some(i) = src {
                    let part = rows[i].cells[left..end].to_vec();
                    rows[dst].cells[left..end].clone_from_slice(&part);
                } else {
                    rows[dst].cells[left..end].fill(Cell::blank(self.style.bg));
                }
                rows[dst].wrapped = false;
                rows[dst].repair(self.style.bg);
            }
            self.dirty.mark_range(top, self.bottom);
            return;
        }
        let first = if down {
            rows.rotate_right(n);
            0
        } else {
            rows.rotate_left(n);
            rows.len() - n
        };
        for row in &mut rows[first..first + n] {
            row.cells.reset(self.style.bg);
            row.wrapped = false;
        }
        self.dirty.mark_range(top, self.bottom);
    }

    fn annotating(&self) -> bool {
        self.pen.annotation.link.is_some() || self.pen.annotation.semantic != Semantic::Output
    }

    fn print_scalar(&mut self, ch: char, wide: bool) {
        let c = self.cursor;
        let advance = c.pending && self.autowrap;
        if advance {
            self.grid[c.y as usize].wrapped = c.x + 1 == self.cols;
            self.dirty.mark(c.y as usize);
            self.cursor.x = self.left_margin;
            self.line_feed();
        }
        let y = self.cursor.y as usize;
        let x = self.cursor.x as usize;
        let width = self.print_edge() + 1;
        assert!(self.cursor.x < width);
        let (next, pending, _) = wrap::print_one(width, self.cursor.x, false);
        // Overwriting either half of a wrapped pair invalidates the spacer
        // on the preceding row. An intact wide replacement keeps the pair.
        if x < 2 && y > 0 && self.grid[y - 1].cells.has_padding() {
            let cells = &self.grid[y].cells;
            let split = match cells[x].kind {
                CellKind::Tail => true,
                CellKind::Wide => !wide,
                _ => wide && x == 0 && cells[1].kind == CellKind::Wide,
            };
            if split {
                let spacer = &mut self.grid[y - 1].cells[self.cols as usize - 1];
                spacer.kind = CellKind::Blank;
                spacer.text.push(' ');
                self.dirty.mark(y - 1);
            }
        }
        if self.ansi & (1 << 4) != 0 {
            let row = &mut self.grid[y];
            let count = 1 + wide as usize;
            if x + count < width as usize {
                if row.cells[x].kind == CellKind::Tail {
                    row.unlink(x, self.style.bg);
                }
                row.cells[x..width as usize].rotate_right(count);
                row.cells[x..x + count].fill(Cell::blank(self.style.bg));
                row.repair(self.style.bg);
            }
        }
        if self.annotating() || !self.grid[y].cells.single(x, ch, self.style) {
            let mut annotation = self.pen.annotation.clone();
            annotation.pin = self.grid[y].cells[x].annotation.pin;
            self.grid[y].unlink(x, self.style.bg);
            self.grid[y].cells[x] = Cell {
                annotation,
                kind: CellKind::Single,
                text: ch.to_string(),
                style: self.style,
            };
        }
        self.dirty.mark(y);
        self.cursor.x = next;
        self.cursor.pending = pending;
    }
}

#[cfg(test)]
mod tests;
