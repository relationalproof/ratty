//! A terminal owns one ordered output stream and its visible grid.
use std::collections::VecDeque;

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
}

impl Cell {
    fn blank() -> Self {
        Self { text: " ".to_string() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub cells: Vec<Cell>,
    pub wrapped: bool,
}

impl Row {
    fn new(cols: u16) -> Self {
        Self { cells: vec![Cell::blank(); cols as usize], wrapped: false }
    }
}

pub struct Terminal {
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
            cols, rows, limit: history_lines,
            cursor: Cursor { x: 0, y: 0, pending: false, visible: true },
            grid: vec![Row::new(cols); rows as usize],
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
            self.grid.push(Row::new(self.cols));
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
        self.grid[y].cells[x].text = ch.to_string();
        self.dirty[y] = true;
        self.cursor.x = next;
        self.cursor.pending = pending;
    }

    /// Consume printable ASCII and basic spacing controls.
    pub fn feed(&mut self, bytes: &[u8]) -> usize {
        for &b in bytes {
            match b {
                8 => self.cursor.x = self.cursor.x.saturating_sub(1),
                9 => self.cursor.x = (self.cursor.x / 8 * 8).saturating_add(8).min(self.cols - 1),
                10..=12 => self.line_feed(),
                13 => self.cursor.x = 0,
                32..=126 => { self.print(b as char); continue; }
                _ => continue,
            }
            self.cursor.pending = false;
        }
        bytes.len()
    }
}

#[cfg(test)]
mod tests;
