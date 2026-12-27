//! Coordinates address the active screen's retained rows, oldest first.
//! Recompute them after scrolling, editing, or changing the grid.
use super::{CellKind, Row, Terminal};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct TextPoint {
    pub row: usize,
    pub column: u16,
}

/// Both endpoints are inclusive. Either endpoint may be the drag origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub start: TextPoint,
    pub end: TextPoint,
    pub rectangular: bool,
}

/// Direction of a linear or rectangular drag in retained row coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionOrder {
    Forward,
    Reverse,
    MirroredForward,
    MirroredReverse,
}

impl Selection {
    pub fn order(self) -> SelectionOrder {
        let (a, b) = (self.start, self.end);
        if self.rectangular && a.row < b.row && a.column > b.column {
            SelectionOrder::MirroredForward
        } else if self.rectangular && a.row > b.row && a.column < b.column {
            SelectionOrder::MirroredReverse
        } else if a > b {
            SelectionOrder::Reverse
        } else {
            SelectionOrder::Forward
        }
    }

    /// Normalize the endpoints, including opposite corners of a rectangle.
    pub fn ordered(self, reverse: bool) -> Self {
        let mut start = self.start.min(self.end);
        let mut end = self.start.max(self.end);
        if self.rectangular {
            (start.column, end.column) = wrap::selection_corners(start.column, end.column);
        }
        if reverse {
            std::mem::swap(&mut start, &mut end);
        }
        Self {
            start,
            end,
            rectangular: self.rectangular,
        }
    }

    /// Test an inclusive point in the same coordinate system as the selection.
    pub fn contains(self, point: TextPoint) -> bool {
        let bounds = self.ordered(false);
        bounds.start <= point
            && point <= bounds.end
            && (!self.rectangular
                || (bounds.start.column..=bounds.end.column).contains(&point.column))
    }
}

impl Row {
    // Keep compact rows compact. A range touching either half includes
    // the entire glyph. Spaces at a hard line end are omitted.
    fn collect_text(
        &self,
        left: u16,
        right: u16,
        text: &mut String,
        mut mark: impl FnMut(usize, u16),
    ) {
        let mut col = 0;
        let mut keep = text.len();
        self.cells.visit(|kind, glyph, _| {
            let x = col;
            col += 1;
            if x > right
                || x < left && !(kind == CellKind::Wide && x + 1 == left)
                || matches!(kind, CellKind::Tail | CellKind::Padding)
            {
                return;
            }
            mark(text.len(), x);
            text.push_str(glyph);
            if glyph != " " || self.wrapped {
                keep = text.len();
            }
        });
        text.truncate(keep);
    }
}

impl Terminal {
    fn retained_row(&self, row: usize) -> &Row {
        if row < self.history.len() {
            &self.history[row]
        } else {
            &self.grid[row - self.history.len()]
        }
    }

    // Scan inward from each edge so select-all can skip interior pages.
    fn trimmed_selection(&self, first: usize, last: usize) -> Option<Selection> {
        let mut buf = [0; 4];
        let mut visible = |row: &Row, x: u16| {
            let (kind, text, _) = row.cells.read(x as usize, &mut buf).unwrap();
            matches!(kind, CellKind::Single | CellKind::Wide)
                && !matches!(text.as_bytes().first(), None | Some(b' ' | b'\t' | 0))
        };
        let start = (first..=last).find_map(|row| {
            let line = self.retained_row(row);
            let column = (0..self.cols).find(|&x| visible(line, x))?;
            Some(TextPoint { row, column })
        })?;
        let mut end = start;
        for row in (start.row..=last).rev() {
            let line = self.retained_row(row);
            let left = if row == start.row { start.column + 1 } else { 0 };
            if let Some(column) = (left..self.cols).rev().find(|&x| visible(line, x)) {
                end = TextPoint { row, column };
                break;
            }
        }
        Some(Selection { start, end, rectangular: false })
    }

    /// Select retained text from the first to the last nonblank glyph.
    pub fn select_all(&self) -> Option<Selection> {
        self.trimmed_selection(0, self.history.len() + self.rows as usize - 1)
    }

    /// Select a logical line across soft wraps, trimming outer spaces and tabs.
    /// An invalid point or a line without text has no selection.
    pub fn select_line(&self, point: TextPoint) -> Option<Selection> {
        let rows = self.history.len() + self.rows as usize;
        if point.row >= rows || point.column >= self.cols {
            return None;
        }
        let mut first = point.row;
        let mut last = point.row;
        while first > 0 && self.retained_row(first - 1).wrapped {
            first -= 1;
        }
        while last + 1 < rows && self.retained_row(last).wrapped {
            last += 1;
        }
        self.trimmed_selection(first, last)
    }

    // A tail belongs to its left neighbor. Margin padding belongs to the
    // wide glyph that was moved to the start of the next physical row.
    fn word_class(&self, index: usize) -> Option<bool> {
        let cols = self.cols as usize;
        let row = self.retained_row(index / cols);
        let mut buf = [0; 4];
        let (kind, text, _) = row.cells.read(index % cols, &mut buf)?;
        let ch = match kind {
            CellKind::Blank => return None,
            CellKind::Single | CellKind::Wide => text.chars().next()?,
            CellKind::Tail | CellKind::Padding => {
                let (owner, x) = if kind == CellKind::Tail {
                    (row, (index % cols).checked_sub(1)?)
                } else {
                    let next = index / cols + 1;
                    if next >= self.history.len() + self.rows as usize {
                        return None;
                    }
                    (self.retained_row(next), 0)
                };
                let (head, text, _) = owner.cells.read(x, &mut buf)?;
                if head != CellKind::Wide {
                    return None;
                }
                text.chars().next()?
            }
        };
        Some("\0 \t'\"│`|:;,()[]{}<>$".contains(ch))
    }

    /// Select a run of word characters or delimiters, crossing only soft wraps.
    /// Unwritten cells have no word. Explicit spaces form a delimiter run.
    pub fn select_word(&self, point: TextPoint) -> Option<Selection> {
        self.select_word_between(point, point)
    }

    /// Search inclusively from the first point toward the second, skipping
    /// unwritten cells. Return the entire word at the first written cell.
    pub fn select_word_between(&self, a: TextPoint, b: TextPoint) -> Option<Selection> {
        let cols = self.cols as usize;
        if !wrap::selection_columns(a.column, b.column, self.cols)
            || a.row.max(b.row) >= self.history.len() + self.rows as usize
        {
            return None;
        }
        let mut left = a.row * cols + a.column as usize;
        let last = b.row * cols + b.column as usize;
        let class = loop {
            if let Some(class) = self.word_class(left) {
                break class;
            }
            if left == last {
                return None;
            }
            left = wrap::selection_step(left as u64, last as u64) as usize;
        };
        let mut right = left;
        let limit = (self.history.len() + self.rows as usize) * cols;
        let joins = |i: usize| i % cols != 0 || self.retained_row(i / cols - 1).wrapped;
        while left > 0 && joins(left) && self.word_class(left - 1) == Some(class) {
            left -= 1;
        }
        while right + 1 < limit && joins(right + 1) && self.word_class(right + 1) == Some(class) {
            right += 1;
        }
        let at = |i: usize| TextPoint { row: i / cols, column: (i % cols) as u16 };
        Some(Selection { start: at(left), end: at(right), rectangular: false })
    }

    /// Extract a range from history and the viewport. Soft wraps join in
    /// linear selections. Rectangles retain physical row breaks.
    pub fn extract(&self, selection: Selection) -> Option<String> {
        let a = selection.start.min(selection.end);
        let b = selection.start.max(selection.end);
        if b.row >= self.history.len() + self.rows as usize || !wrap::selection_columns(a.column, b.column, self.cols) {
            return None;
        }
        let mut text = String::new();
        for i in a.row..=b.row {
            let row = self.retained_row(i);
            let (left, right) = if selection.rectangular {
                wrap::selection_corners(a.column, b.column)
            } else {
                assert!(a.column < self.cols && b.column < self.cols);
                wrap::linear_columns(a.column, b.column, self.cols, i == a.row, i == b.row)
            };
            row.collect_text(left, right, &mut text, |_, _| {});
            if i != b.row && (selection.rectangular || !row.wrapped) {
                text.push('\n');
            }
        }
        Some(text)
    }

    /// Extract all retained logical lines, including empty viewport rows.
    pub fn logical_text(&self) -> String {
        self.extract(Selection {
            start: TextPoint { row: 0, column: 0 },
            end: TextPoint {
                row: self.history.len() + self.rows as usize - 1,
                column: self.cols - 1,
            },
            rectangular: false,
        })
        .unwrap()
    }

    /// Find overlapping literals across the retained screen. ASCII letters
    /// ignore case. Non-ASCII bytes match exactly. Results are oldest first.
    pub fn search(&self, needle: &str, limit: usize) -> Vec<Selection> {
        let mut search = self.start_search(needle, limit);
        search.advance(usize::MAX)
    }

    /// Scan a stable view in batches. Drop the search before mutating the terminal.
    pub fn start_search(&self, needle: &str, limit: usize) -> Search<'_> {
        let key = needle.as_bytes().to_ascii_lowercase();
        let mut prefix = vec![0; key.len()];
        for i in 1..key.len() {
            prefix[i] = advance_match(&key, &prefix, prefix[i - 1], key[i]);
        }
        Search {
            terminal: self,
            remaining: limit,
            key,
            prefix,
            matched: 0,
            positions: std::collections::VecDeque::new(),
            row: 0,
        }
    }
}

fn advance_match(key: &[u8], prefix: &[usize], mut matched: usize, b: u8) -> usize {
    while matched > 0 && key[matched] != b {
        matched = prefix[matched - 1];
    }
    matched + (key[matched] == b) as usize
}

/// KMP search retains one row of scratch space and a window of source
/// coordinates the length of the needle, even for long wrapped lines.
pub struct Search<'a> {
    terminal: &'a Terminal,
    key: Vec<u8>,
    prefix: Vec<usize>,
    matched: usize,
    positions: std::collections::VecDeque<TextPoint>,
    remaining: usize,
    row: usize,
}

impl Search<'_> {
    pub fn finished(&self) -> bool {
        self.remaining == 0
            || self.key.is_empty()
            || self.row >= self.terminal.history.len() + self.terminal.rows as usize
    }

    /// Return just the new matches from at most this many physical rows.
    pub fn advance(&mut self, rows: usize) -> Vec<Selection> {
        let t = self.terminal;
        let mut hits = Vec::new();
        let mut text = String::new();
        let mut points = Vec::new();
        for _ in 0..rows {
            if self.finished() {
                break;
            }
            let row = self.row;
            self.row += 1;
            let r = t.retained_row(row);
            text.clear();
            points.clear();
            r.collect_text(0, t.cols - 1, &mut text, |byte, column| {
                points.push((byte, column))
            });
            if !r.wrapped && self.row < t.history.len() + t.rows as usize {
                while points.last().is_some_and(|&(i, _)| i >= text.len()) {
                    points.pop();
                }
                points.push((text.len(), t.cols - 1));
                text.push('\n');
            }
            let mut cell = 0;
            for (i, byte) in text.bytes().enumerate() {
                if cell + 1 < points.len() && points[cell + 1].0 == i {
                    cell += 1;
                }
                let end = TextPoint {
                    row,
                    column: points[cell].1,
                };
                if self.positions.len() == self.key.len() {
                    self.positions.pop_front();
                }
                self.positions.push_back(end);
                self.matched = advance_match(
                    &self.key,
                    &self.prefix,
                    self.matched,
                    byte.to_ascii_lowercase(),
                );
                if self.matched == self.key.len() {
                    hits.push(Selection {
                        start: self.positions[0],
                        end,
                        rectangular: false,
                    });
                    self.remaining -= 1;
                    if self.remaining == 0 {
                        return hits;
                    }
                    self.matched = self.prefix[self.matched - 1];
                }
            }
        }
        hits
    }
}

impl Terminal {
    /// Track one selection per screen. Endpoints travel with surviving
    /// glyphs. Erasing or evicting either endpoint invalidates the range.
    pub fn set_selection(&mut self, selection: Option<Selection>) -> bool {
        let len = self.history.len();
        if let Some(s) = selection {
            if s.start.row.max(s.end.row) >= len + self.rows as usize
                || !wrap::selection_columns(s.start.column, s.end.column, self.cols)
            {
                return false;
            }
        }
        for row in self.history.iter_mut().chain(&mut self.grid.rows) {
            if let Some(cells) = row.cells.storage.expanded.get_mut() {
                for cell in cells {
                    cell.annotation.anchor = 0;
                }
            }
        }
        if let Some(s) = selection {
            for (point, role) in [(s.start, 1), (s.end, 2)] {
                let r = if point.row < len {
                    &mut self.history[point.row]
                } else {
                    &mut self.grid[point.row - len]
                };
                let mut x = point.column as usize;
                if r.cells[x].kind == CellKind::Tail {
                    x -= 1;
                }
                r.cells[x].annotation.anchor |= role | ((s.rectangular as u8) << 2);
            }
        }
        true
    }

    /// Resolve surviving anchors to the current history and viewport.
    pub fn selection(&self) -> Option<Selection> {
        let (mut start, mut end, mut rectangular) = (None, None, false);
        for (row, r) in self.history.iter().chain(self.viewport()).enumerate() {
            let Some(cells) = r.cells.storage.expanded.get() else {
                continue;
            };
            for (x, cell) in cells.iter().enumerate() {
                let bits = cell.annotation.anchor;
                let point = TextPoint {
                    row,
                    column: x as u16,
                };
                if bits & 1 != 0 {
                    start = Some(point);
                    rectangular = bits & 4 != 0;
                }
                if bits & 2 != 0 {
                    end = Some(point);
                }
            }
        }
        Some(Selection {
            start: start?,
            end: end?,
            rectangular,
        })
    }
}
