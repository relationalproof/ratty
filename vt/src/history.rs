//! The requested line budget survives width changes and terminal resets.
use super::MAX_CELLS;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct HistoryBudget {
    pub(super) lines: usize,
    pub page_rows: usize,
    pub(super) adaptive: bool,
}

impl HistoryBudget {
    pub fn fixed(lines: usize, page_rows: usize) -> Self {
        Self {
            lines,
            page_rows,
            adaptive: false,
        }
    }

    pub fn ghostty(lines: usize, cols: u16) -> Self {
        // Standard x86-64 Linux pages in libghostty-vt 1.0.0 have room
        // for 46,450 eight-byte units after metadata. Each row consumes
        // one header and one unit per cell. The cell array starts at a
        // 128-byte boundary, so round the header count up to 16 units.
        const UNITS: usize = 46_450;
        let width = cols as usize;
        let mut rows = UNITS / (width + 1);
        while rows.next_multiple_of(16) + rows * width > UNITS {
            rows -= 1;
        }
        // A single oversized row needs a dedicated page.
        Self {
            lines,
            page_rows: rows.max(1),
            adaptive: true,
        }
    }

    pub fn resized(self, cols: u16) -> Self {
        if self.adaptive {
            Self::ghostty(self.lines, cols)
        } else {
            self
        }
    }

    pub fn limit(self) -> usize {
        if self.lines == 0 {
            0
        } else {
            self.lines.max(self.page_rows)
        }
    }

    pub fn fits(self, cols: u16, rows: u16) -> bool {
        self.page_rows > 0
            && cols > 0
            && rows > 0
            && self.limit().saturating_add(rows as usize) <= MAX_CELLS / cols as usize
    }
}
