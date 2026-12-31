//! The requested line budget survives width changes and terminal resets.
use super::MAX_CELLS;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct HistoryBudget {
    pub(super) lines: usize,
    pub page_rows: usize,
    pub(super) adaptive: bool,
    // Derived from the requested history and the current width. Neither
    // field is serialized. A zero ceiling rejects every viewport height.
    limit: u32,
    max_rows: u16,
}

impl HistoryBudget {
    pub fn fixed(lines: usize, page_rows: usize, cols: u16) -> Self {
        let limit = wrap::history_limit(lines as u64, page_rows as u64);
        let capacity = MAX_CELLS / (cols as usize).max(1);
        let max_rows = if cols > 0 && page_rows > 0 && wrap::history_fits(limit, 1, capacity as u64) {
            wrap::height_ceiling(capacity as u32, limit as u32) as u16
        } else {
            0
        };
        Self {
            lines,
            page_rows,
            adaptive: false,
            limit: limit.min(MAX_CELLS as u64) as u32,
            max_rows,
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
            adaptive: true,
            ..Self::fixed(lines, rows.max(1), cols)
        }
    }

    #[inline(never)]
    pub fn resized(self, cols: u16) -> Self {
        if self.adaptive {
            Self::ghostty(self.lines, cols)
        } else {
            Self::fixed(self.lines, self.page_rows, cols)
        }
    }

    pub fn limit(self) -> usize {
        self.limit as usize
    }

    pub fn fits(self, rows: u16) -> bool {
        rows > 0 && rows <= self.max_rows
    }
}

#[cfg(test)]
#[test]
fn cached_height_matches_the_combined_cell_limit() {
    for cols in [0, 1, 16, 96, 132, u16::MAX] {
        let capacity = MAX_CELLS / (cols as usize).max(1);
        for lines in [0, 1, 127, capacity - 1, capacity, capacity + 1, usize::MAX] {
            for page in [0, 1, 16, capacity - 1, capacity, usize::MAX] {
                let budget = HistoryBudget::fixed(lines, page, cols);
                let limit = if lines == 0 { 0 } else { lines.max(page) };
                let height = capacity.saturating_sub(limit).min(u16::MAX as usize) as u16;
                for rows in [0, 1, height, height.saturating_add(1), u16::MAX] {
                    let valid = cols > 0 && page > 0 && rows > 0
                        && limit as u128 + rows as u128 <= capacity as u128;
                    assert_eq!(budget.fits(rows), valid);
                    if valid {
                        assert_eq!(budget.limit(), limit);
                    }
                }
                assert_eq!(budget.resized(80).resized(cols), budget);
            }
            let adaptive = HistoryBudget::ghostty(lines, cols);
            assert_eq!(adaptive.resized(80).resized(cols), adaptive);
        }
    }
}
