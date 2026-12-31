//! Terminal width and presentation of Unicode grapheme clusters.
use super::{
    Cell, CellKind, Color, GraphemeState, Row, Terminal, grapheme::properties, properties::*,
    tables,
};

fn contains(ranges: &[(u32, u32)], ch: char) -> bool {
    let cp = ch as u32;
    let i = ranges.partition_point(|&(_, hi)| hi < cp);
    i < ranges.len() && ranges[i].0 <= cp
}

fn zero_width(ch: char, class: u8) -> bool {
    match class {
        EXTEND => !contains(SPACING_EXTEND, ch),
        CONTROL => !matches!(ch as u32, 0xad | 0xfff9..=0xfffb | 0x13430..=0x1343f),
        CR | LF | ZWJ | V | T => true,
        // Hangul fillers and additional zero-width positions in the
        // reference profile outside the Unicode 17 combining ranges.
        _ => matches!(ch as u32,
            0x115f | 0x3164 | 0xffa0 | 0x05c8..=0x05c9 | 0x0b53..=0x0b54
            | 0x1ade..=0x1adf | 0x1aec..=0x1af0 | 0x10ecb..=0x10ecf
            | 0x10ef0..=0x10ef9 | 0x11df0 | 0x1d127..=0x1d128 | 0x1d25b..=0x1d25c),
    }
}

/// Return the standalone terminal width of a scalar in cells. A grapheme
/// containing this scalar can have a different width on the screen.
pub fn codepoint_width(ch: char) -> u8 {
    if zero_width(ch, properties(ch) & 15) {
        0
    } else if contains(tables::WIDE, ch) {
        2
    } else {
        1
    }
}

// These wide ranges contain no combining or spacing marks.
pub(super) fn simple_wide(ch: char) -> bool {
    matches!(ch as u32, 0x3000..=0x301f | 0x3041..=0x3096 | 0x30a0..=0x30ff | 0x3400..=0x9fff | 0xac00..=0xd7a3 | 0xff01..=0xff60)
}

impl Row {
    /// Clear the other half before replacing a wide cell.
    pub(super) fn unlink(&mut self, x: usize, bg: Color) {
        match self.cells[x].kind {
            CellKind::Wide => {
                let head = x as u16;
                let cols = self.cells.len() as u16;
                assert!(head + 1 < cols);
                self.cells[wrap::wide_tail(head, cols) as usize] = Cell::blank(bg);
            }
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
    pub(super) fn join(&mut self, ch: char) -> bool {
        // libghostty prints Latin-1 scalars independently, including after
        // Prepend. The public boundary iterator still applies Unicode GB9b.
        if ch <= '\u{ff}' {
            return false;
        }
        let class = properties(ch) & 15;
        let enabled = self.modes.contains(&2027);
        // Grapheme break properties and standalone display widths differ.
        // Some extending scalars occupy a cell, while Hangul medial and
        // trailing Jamo are zero-width even outside a syllable.
        let zero = zero_width(ch, class);
        if enabled && class == CONTROL {
            return zero;
        }
        let modifier = ('\u{1f3fb}'..='\u{1f3ff}').contains(&ch);
        if wrap::legacy_spacing(enabled as u16, zero as u16) {
            return false;
        }
        let y = self.cursor.y as usize;
        let pending = self.cursor.pending && (enabled || self.autowrap);
        let end = self.cursor.x as usize + pending as usize;
        if end == 0 {
            return zero;
        }
        let edge = self.print_edge() as usize;
        let row = &mut self.grid[y];
        let mut x = end - 1;
        if row.cells[x].kind == CellKind::Tail {
            x -= 1;
        }
        let base = &row.cells[x];
        if matches!(base.kind, CellKind::Blank | CellKind::Padding) {
            return zero;
        }
        let selector = matches!(ch, '\u{fe0e}' | '\u{fe0f}');
        if !enabled {
            // Legacy width attaches zero-width scalars without remeasuring
            // the cell. Only pictographs outside the modifier-base class
            // accept a presentation selector in this mode.
            if selector {
                let first = base.text.chars().next().unwrap();
                if properties(first) & 16 == 0 || contains(MODIFIER_BASES, first) {
                    return true;
                }
            }
            if wrap::cell_append(base.text.len() as u64, ch.len_utf8() as u64) {
                row.cells[x].text.push(ch);
                self.dirty.mark(y);
            }
            return true;
        }
        if modifier && !contains(MODIFIER_BASES, base.text.chars().last().unwrap()) {
            return false;
        }
        // Reconstruct context from the actual cell after cursor movement,
        // edits, and resize. The storage limit bounds the amount of work.
        let mut state = GraphemeState::new();
        for c in base.text.chars() {
            state.push_cell(c);
        }
        if state.push(ch) {
            return zero;
        }
        if selector {
            let previous = base.text.chars().last().unwrap() as u32;
            if VARIANTS.binary_search(&previous).is_err() {
                return true;
            }
        }
        // A single cell may not retain an unlimited stream of combining marks.
        if !wrap::cell_append(base.text.len() as u64, ch.len_utf8() as u64) {
            return true;
        }
        let grow = base.kind == CellKind::Single
            && class != PREPEND
            && ((!zero && !modifier) || ch == '\u{fe0f}');
        let shrink = wrap::text_selector((base.kind == CellKind::Wide) as u32, ch as u32);
        let style = base.style;
        // A selector or joining scalar can widen an already printed glyph
        // at the margin. Move its full text and attributes to the next row.
        if grow && x == edge {
            if !self.autowrap || self.cols == 1 {
                return true;
            }
            let mut head = base.clone();
            head.kind = CellKind::Wide;
            head.text.push(ch);
            row.cells[x] = if x + 1 == row.cells.len() {
                Cell {
                    annotation: super::Annotation::default(),
                    text: String::new(),
                    kind: CellKind::Padding,
                    style,
                }
            } else {
                Cell::blank(style.bg)
            };
            row.wrapped = x + 1 == row.cells.len();
            self.dirty.mark(y);
            self.cursor.x = self.left_margin;
            self.line_feed();
            let y = self.cursor.y as usize;
            let target = &mut self.grid[y];
            let start = self.left_margin as usize;
            target.unlink(start, style.bg);
            target.unlink(start + 1, style.bg);
            let tail = Cell {
                annotation: super::Annotation {
                    anchor: 0,
                    pin: 0,
                    ..head.annotation.clone()
                },
                text: String::new(),
                kind: CellKind::Tail,
                style,
            };
            wrap::install_wide(&mut target.cells[start..start + 2], head, tail);
            self.cursor.x = (self.left_margin + 2).min(self.right_margin);
            self.cursor.pending = self.left_margin + 1 == self.right_margin;
            self.dirty.mark(y);
            return true;
        }
        row.cells[x].text.push(ch);
        if shrink {
            row.cells[x].kind = CellKind::Single;
            row.cells[x + 1] = Cell::blank(style.bg);
            self.cursor.x = (x + 1) as u16;
            self.cursor.pending = false;
        } else if grow && x + 1 < row.cells.len() {
            row.unlink(x + 1, style.bg);
            row.cells[x].kind = CellKind::Wide;
            row.cells[x + 1] = Cell {
                annotation: super::Annotation {
                    anchor: 0,
                    pin: 0,
                    ..row.cells[x].annotation.clone()
                },
                text: String::new(),
                kind: CellKind::Tail,
                style,
            };
            self.cursor.x = (x + 2).min(edge) as u16;
            self.cursor.pending = x + 1 == edge;
        }
        self.dirty.mark(y);
        true
    }

    pub(super) fn print(&mut self, ch: char) {
        let c = self.cursor;
        if !self.partial_width()
            && !c.pending
            && self.ansi & (1 << 4) == 0
            && !self.annotating()
            && simple_wide(ch)
            && c.x + 1 < self.cols
            && self.grid[c.y as usize]
                .cells
                .wide(c.x as usize, ch, self.style)
        {
            self.dirty.mark(c.y as usize);
            self.previous_char = Some(ch);
            self.cursor.pending = c.x + 2 == self.cols;
            self.cursor.x = (c.x + 2).min(self.cols - 1);
            return;
        }
        if ch.is_control() || self.join(ch) {
            return;
        }
        // Joined marks leave the last printable base unchanged.
        self.previous_char = Some(ch);
        let wide = !ch.is_ascii() && contains(tables::WIDE, ch);
        let c = self.cursor;
        if wide && self.cols == 1 {
            self.print_scalar('�', false);
            return;
        }
        if wide && (!c.pending || !self.autowrap) && c.x == self.print_edge() {
            if !self.autowrap {
                self.cursor.pending = false;
                return;
            }
            let row = &mut self.grid[c.y as usize];
            row.unlink(c.x as usize, self.style.bg);
            row.cells[c.x as usize] = if c.x + 1 == self.cols {
                Cell {
                    text: String::new(),
                    annotation: super::Annotation::default(),
                    kind: CellKind::Padding,
                    style: self.style,
                }
            } else {
                Cell::blank(self.style.bg)
            };
            self.cursor.pending = true;
        }
        self.print_scalar(ch, wide);
        if wide {
            let y = self.cursor.y as usize;
            let x = self.cursor.x as usize;
            let edge = self.print_edge() as usize;
            let row = &mut self.grid[y];
            row.unlink(x, self.style.bg);
            row.cells[x - 1].kind = CellKind::Wide;
            row.cells[x] = Cell {
                annotation: self.pen.annotation.clone(),
                text: String::new(),
                kind: CellKind::Tail,
                style: self.style,
            };
            self.cursor.pending = x == edge;
            self.cursor.x = (x + 1).min(edge) as u16;
        }
    }
}
