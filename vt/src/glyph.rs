//! Terminal width and a bounded subset of grapheme joining.
use super::{Cell, CellKind, Color, Row, Terminal, tables};

fn contains(ranges: &[(u32, u32)], ch: char) -> bool {
    let cp = ch as u32;
    let i = ranges.partition_point(|&(_, hi)| hi < cp);
    i < ranges.len() && ranges[i].0 <= cp
}

fn regional(c: char) -> bool {
    (0x1f1e6..=0x1f1ff).contains(&(c as u32))
}

fn pictograph(c: char) -> bool {
    matches!(c as u32, 0x2600..=0x27ff | 0x1f000..=0x1faff)
}

// These wide ranges contain no combining or spacing marks.
pub(super) fn simple_wide(ch: char) -> bool {
    matches!(ch as u32, 0x3000..=0x301f | 0x3041..=0x3096 | 0x30a0..=0x30ff | 0x3400..=0x9fff | 0xac00..=0xd7a3 | 0xff01..=0xff60)
}

impl Row {
    /// Clear the other half before replacing a wide cell.
    pub(super) fn unlink(&mut self, x: usize, bg: Color) {
        match self.cells[x].kind {
            CellKind::Wide => self.cells[x + 1] = Cell::blank(bg),
            CellKind::Tail => self.cells[x - 1] = Cell::blank(bg),
            _ => {}
        }
    }

    pub(super) fn repair(&mut self, bg: Color) {
        for i in 0..self.cells.len() {
            let broken = match self.cells[i].kind {
                CellKind::Wide => {
                    i + 1 == self.cells.len() || self.cells[i + 1].kind != CellKind::Tail
                }
                CellKind::Tail => i == 0 || self.cells[i - 1].kind != CellKind::Wide,
                CellKind::Padding => i + 1 != self.cells.len(),
                _ => false,
            };
            if broken {
                self.cells[i] = Cell::blank(bg);
            }
        }
    }
}

impl Terminal {
    /// A combining mark may arrive in a later feed, including at the right margin.
    fn join(&mut self, ch: char) -> bool {
        let zero = contains(tables::EXTEND, ch)
            || matches!(ch as u32, 0x200c | 0x200d | 0x1f3fb..=0x1f3ff);
        let spacing = contains(tables::SPACING, ch);
        let y = self.cursor.y as usize;
        let end = self.cursor.x as usize + self.cursor.pending as usize;
        if end == 0 {
            return zero || spacing;
        }
        let row = &mut self.grid[y];
        let mut x = end - 1;
        if row.cells[x].kind == CellKind::Tail {
            x -= 1;
        }
        let base = &row.cells[x];
        if matches!(base.kind, CellKind::Blank | CellKind::Padding) {
            return zero || spacing;
        }
        let last = base.text.chars().last().unwrap();
        let pair = regional(ch) && regional(last) && base.text.len() == 4;
        let zwj =
            last == '\u{200d}' && pictograph(ch) && pictograph(base.text.chars().next().unwrap());
        let linked = contains(tables::LINKER, last) && ch.is_alphabetic();
        if !(zero || spacing || pair || zwj || linked) {
            return false;
        }
        // A single cell may not retain an unlimited stream of combining marks.
        if base.text.len() + ch.len_utf8() > 128 {
            return true;
        }
        let grow = base.kind == CellKind::Single && (spacing || linked || ch == '\u{fe0f}' || zwj);
        let style = base.style;
        row.cells[x].text.push(ch);
        if grow && x + 1 < row.cells.len() {
            row.unlink(x + 1, style.bg);
            row.cells[x].kind = CellKind::Wide;
            row.cells[x + 1] = Cell {
                text: String::new(),
                kind: CellKind::Tail,
                style,
            };
            self.cursor.x = (x + 2).min(row.cells.len() - 1) as u16;
            self.cursor.pending = x + 2 == row.cells.len();
        }
        self.dirty[y] = true;
        true
    }

    pub(super) fn print(&mut self, ch: char) {
        let c = self.cursor;
        if simple_wide(ch)
            && c.x + 1 < self.cols
            && self.grid[c.y as usize]
                .cells
                .wide(c.x as usize, ch, self.style)
        {
            self.dirty[c.y as usize] = true;
            self.cursor.pending = c.x + 2 == self.cols;
            self.cursor.x = (c.x + 2).min(self.cols - 1);
            return;
        }
        if !ch.is_ascii() && (ch.is_control() || self.join(ch)) {
            return;
        }
        let wide = !ch.is_ascii() && (regional(ch) || contains(tables::WIDE, ch));
        let c = self.cursor;
        if wide && self.cols == 1 {
            self.print_single('�');
            return;
        }
        if wide && (!c.pending || !self.autowrap) && c.x + 1 == self.cols {
            if !self.autowrap {
                self.cursor.pending = false;
                return;
            }
            let row = &mut self.grid[c.y as usize];
            row.unlink(c.x as usize, self.style.bg);
            row.cells[c.x as usize] = Cell {
                text: String::new(),
                kind: CellKind::Padding,
                style: self.style,
            };
            self.cursor.pending = true;
        }
        self.print_single(ch);
        if wide {
            let y = self.cursor.y as usize;
            let x = self.cursor.x as usize;
            let row = &mut self.grid[y];
            row.unlink(x, self.style.bg);
            row.cells[x - 1].kind = CellKind::Wide;
            row.cells[x] = Cell {
                text: String::new(),
                kind: CellKind::Tail,
                style: self.style,
            };
            self.cursor.pending = x + 1 == row.cells.len();
            self.cursor.x = (x + 1).min(row.cells.len() - 1) as u16;
        }
    }
}
