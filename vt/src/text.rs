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
    /// Extract a range from history and the viewport. Soft wraps join in
    /// linear selections. Rectangles retain physical row breaks.
    pub fn extract(&self, selection: Selection) -> Option<String> {
        let a = selection.start.min(selection.end);
        let b = selection.start.max(selection.end);
        if b.row >= self.history.len() + self.rows as usize || a.column.max(b.column) >= self.cols {
            return None;
        }
        let mut text = String::new();
        for i in a.row..=b.row {
            let row = if i < self.history.len() {
                &self.history[i]
            } else {
                &self.grid[i - self.history.len()]
            };
            let (left, right) = if selection.rectangular {
                (a.column.min(b.column), a.column.max(b.column))
            } else {
                (
                    if i == a.row { a.column } else { 0 },
                    if i == b.row { b.column } else { self.cols - 1 },
                )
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
        let mut hits = Vec::new();
        if needle.is_empty() || limit == 0 {
            return hits;
        }
        let mut text = String::new();
        let mut points = Vec::new();
        for (row, r) in self.history.iter().chain(self.viewport()).enumerate() {
            let start = points.len();
            r.collect_text(0, self.cols - 1, &mut text, |byte, column| {
                points.push((byte, TextPoint { row, column }));
            });
            if !r.wrapped {
                // Discard locations for trimmed trailing spaces before adding
                // the logical separator at the same byte offset.
                while points.len() > start && points.last().unwrap().0 >= text.len() {
                    points.pop();
                }
                if row + 1 < self.history.len() + self.rows as usize {
                    points.push((
                        text.len(),
                        TextPoint {
                            row,
                            column: self.cols - 1,
                        },
                    ));
                    text.push('\n');
                }
            }
        }
        if needle.len() > text.len() {
            return hits;
        }
        // KMP prefix lengths allow overlaps without rescanning long runs.
        let key = needle.as_bytes().to_ascii_lowercase();
        let mut prefix = vec![0; key.len()];
        let advance = |mut n: usize, b: u8, prefix: &[usize]| {
            while n > 0 && key[n] != b {
                n = prefix[n - 1];
            }
            n + (key[n] == b) as usize
        };
        for i in 1..key.len() {
            prefix[i] = advance(prefix[i - 1], key[i], &prefix);
        }
        let point = |offset| points[points.partition_point(|&(i, _)| i <= offset) - 1].1;
        let mut n = 0;
        for (i, b) in text.bytes().enumerate() {
            n = advance(n, b.to_ascii_lowercase(), &prefix);
            if n == key.len() {
                hits.push(Selection {
                    start: point(i + 1 - n),
                    end: point(i),
                    rectangular: false,
                });
                if hits.len() == limit {
                    break;
                }
                n = prefix[n - 1];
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
                || s.start.column.max(s.end.column) >= self.cols
            {
                return false;
            }
        }
        for row in self.history.iter_mut().chain(&mut self.grid.rows) {
            if let Some(cells) = row.cells.expanded.get_mut() {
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
            let Some(cells) = r.cells.expanded.get() else {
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
