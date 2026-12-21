//! Keep single-scalar rows compact until a host reads cells or a complex
//! edit needs the full grapheme representation.
use super::{Cell, CellKind, Color, Style};
use std::ops::{Deref, DerefMut};
use std::sync::OnceLock;

/// A row of cells. Indexing and iteration expose the expanded cell slice.
/// Zero denotes an untouched blank. The high byte selects a row-local style.
#[derive(Clone, Debug)]
pub struct Cells {
    codes: Vec<u32>,
    palette: Vec<Style>,
    expanded: OnceLock<Vec<Cell>>,
}

impl Cells {
    pub(super) fn new(cols: u16, bg: Color) -> Self {
        let mut cells = Self {
            codes: vec![0; cols as usize],
            palette: Vec::new(),
            expanded: OnceLock::new(),
        };
        if bg != Color::Default {
            cells.reset(bg);
        }
        cells
    }

    pub(super) fn reset(&mut self, bg: Color) {
        if self.expanded.get_mut().is_some() {
            self.expanded.take();
        }
        self.palette.clear();
        let code = if bg == Color::Default {
            0
        } else {
            self.palette.push(Style {
                bg,
                ..Style::plain()
            });
            1 << 24
        };
        self.codes.fill(code);
    }

    fn tag(&mut self, style: Style) -> Option<u32> {
        if self.expanded.get_mut().is_some() {
            return None;
        }
        if style == Style::plain() {
            return Some(0);
        }
        if let Some(i) = self.palette.iter().position(|s| *s == style) {
            return Some(((i + 1) as u32) << 24);
        }
        if self.palette.len() == 255 {
            return None;
        }
        self.palette.push(style);
        Some((self.palette.len() as u32) << 24)
    }

    pub(super) fn single(&mut self, x: usize, ch: char, style: Style) -> bool {
        let Some(tag) = self.tag(style) else {
            return false;
        };
        self.codes[x] = tag | ch as u32;
        true
    }

    fn expand(&self) -> Vec<Cell> {
        let mut cells = Vec::with_capacity(self.codes.len());
        for &code in &self.codes {
            let id = (code >> 24) as usize;
            let style = if id == 0 {
                Style::plain()
            } else {
                self.palette[id - 1]
            };
            let value = code & 0xffffff;
            cells.push(if value == 0 {
                Cell::blank(style.bg)
            } else {
                Cell {
                    text: char::from_u32(value).unwrap().to_string(),
                    kind: CellKind::Single,
                    style,
                }
            });
        }
        cells
    }
}

impl Deref for Cells {
    type Target = [Cell];

    fn deref(&self) -> &[Cell] {
        if self.expanded.get().is_none() {
            let _ = self.expanded.set(self.expand());
        }
        self.expanded.get().unwrap()
    }
}

impl DerefMut for Cells {
    fn deref_mut(&mut self) -> &mut [Cell] {
        if self.expanded.get_mut().is_none() {
            let _ = self.expanded.set(self.expand());
        }
        self.expanded.get_mut().unwrap()
    }
}

impl<'a> IntoIterator for &'a Cells {
    type Item = &'a Cell;
    type IntoIter = std::slice::Iter<'a, Cell>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl PartialEq for Cells {
    fn eq(&self, other: &Self) -> bool {
        self[..] == other[..]
    }
}

impl Eq for Cells {}
