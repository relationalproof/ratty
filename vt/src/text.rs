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
    // the entire glyph. Untouched cells at a hard line end are omitted.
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
            if kind != CellKind::Blank || self.wrapped {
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

    /// Find nonoverlapping, case-sensitive literals on logical lines.
    /// A match inside a grapheme selects the complete display cell.
    pub fn search(&self, needle: &str, limit: usize) -> Vec<Selection> {
        let mut hits = Vec::new();
        if needle.is_empty() || limit == 0 {
            return hits;
        }
        let mut line = String::new();
        let mut points = Vec::new();
        for (row, r) in self.history.iter().chain(self.viewport()).enumerate() {
            r.collect_text(0, self.cols - 1, &mut line, |byte, column| {
                points.push((byte, TextPoint { row, column }));
            });
            if r.wrapped && row + 1 < self.history.len() + self.rows as usize {
                continue;
            }
            let point = |offset| points[points.partition_point(|&(i, _)| i <= offset) - 1].1;
            for (i, _) in line.match_indices(needle) {
                hits.push(Selection {
                    start: point(i),
                    end: point(i + needle.len() - 1),
                    rectangular: false,
                });
                if hits.len() == limit {
                    return hits;
                }
            }
            line.clear();
            points.clear();
        }
        hits
    }
}
