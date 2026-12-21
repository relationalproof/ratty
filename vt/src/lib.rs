//! A terminal owns one ordered output stream and its visible grid.
use std::collections::VecDeque;

pub use osc7501::{Message, Terminator};
mod parser;
mod style;
pub use style::{Color, Style};

#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    Bell,
    Title(String),
    WorkingDirectory(String),
    Prompt(String),
    Progress(String),
    ProgramStatus(Message, Terminator),
    SynchronizedOutput(bool),
    PtyWrite(Vec<u8>),
    Reset,
}

const MAX_CELLS: usize = 1_048_576;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    pub x: u16,
    pub y: u16,
    pub pending: bool,
    pub visible: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    pub text: String,
    pub style: Style,
}

impl Cell {
    fn blank(bg: Color) -> Self {
        Self { text: " ".to_string(), style: Style { bg, ..Style::plain() } }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub cells: Vec<Cell>,
    pub wrapped: bool,
}

impl Row {
    fn new(cols: u16, bg: Color) -> Self {
        Self { cells: vec![Cell::blank(bg); cols as usize], wrapped: false }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Terminal {
    parser: parser::Parser,
    events: Vec<Event>,
    saved: Cursor,
    style: Style,
    saved_style: Style,
    cols: u16,
    rows: u16,
    cursor: Cursor,
    grid: Vec<Row>,
    history: VecDeque<Row>,
    limit: usize,
    dirty: Vec<bool>,
}

impl Terminal {
    /// Reject empty grids and excessive combined viewport and history budgets.
    pub fn new(cols: u16, rows: u16, history_lines: usize) -> Option<Self> {
        if cols == 0 || rows == 0 || history_lines.saturating_add(rows as usize) > MAX_CELLS / cols as usize {
            return None;
        }
        Some(Self {
            parser: parser::Parser::new(),
            events: Vec::new(),
            style: Style::plain(),
            saved_style: Style::plain(),
            saved: Cursor { x: 0, y: 0, pending: false, visible: true },
            cols, rows, limit: history_lines,
            cursor: Cursor { x: 0, y: 0, pending: false, visible: true },
            grid: vec![Row::new(cols, Color::Default); rows as usize],
            history: VecDeque::new(),
            dirty: vec![true; rows as usize],
        })
    }

    pub fn cursor(&self) -> Cursor { self.cursor }
    pub fn viewport(&self) -> &[Row] { &self.grid }
    pub fn history(&self) -> &VecDeque<Row> { &self.history }

    /// Row damage only. Renderers track cursor changes independently.
    pub fn take_dirty_rows(&mut self) -> Vec<u16> {
        let mut rows = Vec::new();
        for y in 0..self.rows {
            if self.dirty[y as usize] {
                rows.push(y);
                self.dirty[y as usize] = false;
            }
        }
        rows
    }

    /// Preserve physical line breaks and omit trailing spaces on each row.
    pub fn plain_text(&self) -> String {
        let mut result = String::new();
        for (i, row) in self.grid.iter().enumerate() {
            if i != 0 { result.push('\n'); }
            let mut line = String::new();
            for cell in &row.cells { line.push_str(&cell.text); }
            result.push_str(line.trim_end_matches(' '));
        }
        result
    }

    fn line_feed(&mut self) {
        self.cursor.pending = false;
        if self.cursor.y + 1 < self.rows {
            self.cursor.y += 1;
        } else {
            let old = self.grid.remove(0);
            if self.limit != 0 {
                if self.history.len() == self.limit { self.history.pop_front(); }
                self.history.push_back(old);
            }
            self.grid.push(Row::new(self.cols, self.style.bg));
            self.dirty.fill(true);
        }
    }

    fn print(&mut self, ch: char) {
        let c = self.cursor;
        assert!(c.x < self.cols && (!c.pending || c.x + 1 == self.cols));
        let (next, pending, advance) = wrap::print_one(self.cols, c.x, c.pending);
        if advance {
            self.grid[c.y as usize].wrapped = true;
            self.dirty[c.y as usize] = true;
            self.line_feed();
        }
        let y = self.cursor.y as usize;
        let x = if advance { 0 } else { c.x as usize };
        self.grid[y].cells[x] = Cell { text: ch.to_string(), style: self.style };
        self.dirty[y] = true;
        self.cursor.x = next;
        self.cursor.pending = pending;
    }

}

#[cfg(test)]
mod tests;
