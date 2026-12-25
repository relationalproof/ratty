//! Keep single-scalar rows compact until a host reads cells or a complex
//! edit needs the full grapheme representation.
use super::{Cell, CellKind, Color, Style};
use std::ops::{Deref, DerefMut};
use std::sync::OnceLock;

// The bottom 21 bits hold a scalar. The two flags preserve wide pairs.
const WIDE: u32 = 1 << 21;
const TAIL: u32 = 1 << 22;

/// A row of cells. Indexing and iteration expose the expanded cell slice.
/// Zero denotes an untouched blank. The high byte selects a row-local style.
#[derive(Clone, Debug)]
pub struct Cells {
    // Height changes and scrolling transfer ownership of a small handle.
    // Keep the representation stable while rows move between containers.
    pub(super) storage: Box<Storage>,
}

#[derive(Clone, Debug)]
pub(super) struct Storage {
    pub(super) codes: Vec<u32>,
    pub(super) palette: Vec<Style>,
    pub(super) expanded: OnceLock<Vec<Cell>>,
}

impl Cells {
    pub(super) fn new(cols: u16, bg: Color) -> Self {
        let mut cells = Self {
            storage: Box::new(Storage {
                codes: vec![0; cols as usize],
                palette: Vec::new(),
                expanded: OnceLock::new(),
            }),
        };
        if bg != Color::Default {
            cells.reset(bg);
        }
        cells
    }

    // Padding is only created in the expanded representation.
    pub(super) fn has_padding(&self) -> bool {
        self.storage.expanded
            .get()
            .is_some_and(|cells| cells.last().unwrap().kind == CellKind::Padding)
    }

    pub(super) fn has_prompt(&self) -> bool {
        self.storage.expanded.get().is_some_and(|cells| {
            cells
                .iter()
                .any(|cell| cell.annotation.semantic == super::Semantic::Prompt)
        })
    }

    // A height reduction may discard background-only rows. Keep explicit
    // spaces and any tracked endpoint or image pin, even on an erased row.
    pub(super) fn trimmable(&self) -> bool {
        if let Some(cells) = self.storage.expanded.get() {
            cells.iter().all(|c| {
                c.kind == CellKind::Blank && c.annotation.pin == 0 && c.annotation.anchor == 0
            })
        } else {
            // Empty rows dominate height changes. Combine the cell bits
            // before masking so the compiler can scan several columns at once.
            self.storage.codes.iter().fold(0, |bits, code| bits | code) & 0xffffff == 0
        }
    }

    // Printed spaces and erased cells with a background still occupy columns.
    // In compact rows the only blank with a default background is code zero.
    pub(super) fn content_len(&self) -> usize {
        let last = if let Some(cells) = self.storage.expanded.get() {
            cells.iter().rposition(|c| {
                c.kind != CellKind::Blank || c.style.bg != Color::Default || c.annotation.pin != 0
            })
        } else {
            self.storage.codes.iter().rposition(|&code| code != 0)
        };
        last.map_or(0, |i| i + 1)
    }

    // Reuse storage when a physical row stays intact. A clipped wide
    // head and old right-edge padding no longer represent valid cells.
    pub(super) fn resize(&mut self, cols: usize) {
        let old = self.storage.codes.len();
        self.storage.codes.resize(cols, 0);
        if let Some(cells) = self.storage.expanded.get_mut() {
            cells.resize_with(cols, || Cell::blank(Color::Default));
            if cols > old && cells[old - 1].kind == CellKind::Padding {
                cells[old - 1] = Cell::blank(Color::Default);
            }
            if cells[cols - 1].kind == CellKind::Wide {
                cells[cols - 1] = Cell::blank(Color::Default);
            }
        } else if self.storage.codes[cols - 1] & WIDE != 0 {
            self.storage.codes[cols - 1] = 0;
        }
    }

    // Copy only intact pairs and compatible style indices. A fresh row
    // can inherit the source palette. Otherwise fall back to styled cells.
    pub(super) fn copy_run(&mut self, x: usize, src: &Self, offset: usize, count: usize) -> bool {
        if src.storage.expanded.get().is_some() || self.storage.expanded.get().is_some() {
            return false;
        }
        let codes = &src.storage.codes[offset..offset + count];
        if codes[count - 1] & WIDE != 0 {
            return false;
        }
        if x == 0 {
            self.storage.palette.clone_from(&src.storage.palette);
        } else if !src.storage.palette.is_empty() && self.storage.palette != src.storage.palette {
            return false;
        }
        wrap::copy_codes(&mut self.storage.codes[x..x + count], codes);
        true
    }

    pub(super) fn reset(&mut self, bg: Color) {
        if self.storage.expanded.get_mut().is_some() {
            self.storage.expanded.take();
        }
        self.storage.palette.clear();
        let code = if bg == Color::Default {
            0
        } else {
            self.storage.palette.push(Style {
                bg,
                ..Style::plain()
            });
            1 << 24
        };
        self.storage.codes.fill(code);
    }

    fn tag(&mut self, style: Style) -> Option<u32> {
        if self.storage.expanded.get_mut().is_some() {
            return None;
        }
        if style == Style::plain() {
            return Some(0);
        }
        if let Some(i) = self.storage.palette.iter().position(|s| *s == style) {
            return Some(((i + 1) as u32) << 24);
        }
        if self.storage.palette.len() == 255 {
            return None;
        }
        self.storage.palette.push(style);
        Some((self.storage.palette.len() as u32) << 24)
    }

    /// Erase a nonempty compact range and both halves of any split pair.
    /// Fall back to the expanded path when a new palette slot is unavailable.
    pub(super) fn erase(&mut self, start: usize, end: usize, bg: Color) -> bool {
        let Some(blank) = self.tag(Style {
            bg,
            ..Style::plain()
        }) else {
            return false;
        };
        let start = wrap::erase_start(start as u16, self.storage.codes[start] & TAIL != 0) as usize;
        let end = wrap::erase_end(
            end as u16,
            self.storage.codes.len() as u16,
            self.storage.codes[end - 1] & WIDE != 0,
        ) as usize;
        self.storage.codes[start..end].fill(blank);
        true
    }

    pub(super) fn ascii(&mut self, x: usize, bytes: &[u8], style: Style) -> bool {
        let Some(tag) = self.tag(style) else {
            return false;
        };
        let run = &mut self.storage.codes[x..x + bytes.len()];
        // Overwriting whole pairs is safe. A split pair needs unlinking.
        if run[0] & TAIL != 0 || run[run.len() - 1] & WIDE != 0 {
            return false;
        }
        for (cell, &byte) in run.iter_mut().zip(bytes) {
            *cell = tag | byte as u32;
        }
        true
    }

    pub(super) fn single(&mut self, x: usize, ch: char, style: Style) -> bool {
        let Some(tag) = self.tag(style) else {
            return false;
        };
        if self.storage.codes[x] & (WIDE | TAIL) != 0 {
            return false;
        }
        self.storage.codes[x] = tag | ch as u32;
        true
    }

    /// Accept a non-combining full-width character when the previous cell
    /// cannot end in a linker and no existing pair would be split.
    pub(super) fn wide(&mut self, x: usize, ch: char, style: Style) -> bool {
        self.wide_run(x, std::iter::once(ch), style).0 == 1
    }

    /// Commit only the prefix that fits intact. A pair may be overwritten
    /// in full. Stop before either edge would split a preexisting pair.
    /// Return the last committed scalar for REP. The iterator may have
    /// yielded one extra character before a split pair stopped the run.
    pub(super) fn wide_run(
        &mut self,
        x: usize,
        chars: impl Iterator<Item = char>,
        style: Style,
    ) -> (usize, Option<char>) {
        // A Hangul leading Jamo can join a following precomposed syllable.
        if x >= 2
            && self.storage.codes[x - 1] & TAIL != 0
            && matches!(self.storage.codes[x-2] & 0x1fffff, 0x1100..=0x115f | 0xa960..=0xa97c)
        {
            return (0, None);
        }
        if x > 0 && self.storage.codes[x - 1] & 0x1fffff > 127 {
            return (0, None);
        }
        let Some(tag) = self.tag(style) else {
            return (0, None);
        };
        let mut n = 0;
        let mut last = None;
        for (pair, ch) in self.storage.codes[x..].chunks_exact_mut(2).zip(chars) {
            if pair[0] & TAIL != 0 || pair[1] & WIDE != 0 {
                break;
            }
            pair[0] = tag | WIDE | ch as u32;
            pair[1] = tag | TAIL;
            last = Some(ch);
            n += 1;
        }
        (n, last)
    }

    /// Copy a compact row for later comparison with `matches_compact`.
    /// Return None for expanded rows to avoid cloning strings and annotations.
    pub fn compact_snapshot(&self) -> Option<Self> {
        self.storage.expanded.get().is_none().then(|| self.clone())
    }

    /// True if two compact rows have identical codes and style palettes.
    /// A renderer can reuse the cell payload while handling wrap flags
    /// separately. False includes expanded rows and different unused styles.
    pub fn matches_compact(&self, other: &Self) -> bool {
        self.storage.expanded.get().is_none()
            && other.storage.expanded.get().is_none()
            && self.storage.codes == other.storage.codes
            && self.storage.palette == other.storage.palette
    }

    /// True when every column is an unstyled, unannotated blank. A printed
    /// space is text. Reading this predicate keeps compact rows compact.
    pub fn is_plain_blank(&self) -> bool {
        if let Some(cells) = self.storage.expanded.get() {
            cells.iter().all(|cell| {
                cell.kind == CellKind::Blank
                    && cell.style == Style::plain()
                    && cell.annotation == super::Annotation::default()
            })
        } else {
            self.storage.codes.iter().all(|&code| code == 0)
        }
    }

    /// Visit each column without materializing compact rows. A text borrow
    /// lasts for one callback. Blank cells contain a space and tails are empty.
    pub fn visit(&self, mut emit: impl FnMut(CellKind, &str, Style)) {
        self.walk(false, |_, kind, text, style| emit(kind, text, style));
    }

    /// Emit a positive column count followed by the repeated cell. Identical
    /// compact codes share one decode. Runs need not be maximal, and expanded
    /// cells are always emitted individually. Annotations are not included.
    pub fn visit_runs(&self, emit: impl FnMut(usize, CellKind, &str, Style)) {
        self.walk(true, emit);
    }

    fn walk(&self, group: bool, mut emit: impl FnMut(usize, CellKind, &str, Style)) {
        if let Some(cells) = self.storage.expanded.get() {
            for cell in cells {
                emit(1, cell.kind, &cell.text, cell.style);
            }
            return;
        }
        let mut buf = [0; 4];
        let mut rest = self.storage.codes.as_slice();
        while let Some(&code) = rest.first() {
            let mut count = 1;
            if group {
                while count < rest.len() && rest[count] == code {
                    count += 1;
                }
            }
            rest = &rest[count..];
            let (kind, text, style) = self.decode(code, &mut buf);
            emit(count, kind, text, style);
        }
    }

    /// Read one cell without expanding a compact row. A compact scalar borrows
    /// the caller's UTF-8 scratch space. A grapheme borrows the row itself.
    pub fn read<'a>(&'a self, x: usize, buf: &'a mut [u8; 4]) -> Option<(CellKind, &'a str, Style)> {
        if x >= self.storage.codes.len() {
            return None;
        }
        if let Some(cells) = self.storage.expanded.get() {
            let c = &cells[x];
            return Some((c.kind, &c.text, c.style));
        }
        Some(self.decode(self.storage.codes[x], buf))
    }

    fn decode<'a>(&self, code: u32, buf: &'a mut [u8; 4]) -> (CellKind, &'a str, Style) {
        let id = (code >> 24) as usize;
        let style = if id == 0 { Style::plain() } else { self.storage.palette[id - 1] };
        let value = code & 0x1fffff;
        if code & TAIL != 0 {
            (CellKind::Tail, "", style)
        } else if value == 0 {
            (CellKind::Blank, " ", style)
        } else {
            let kind = if code & WIDE != 0 { CellKind::Wide } else { CellKind::Single };
            (kind, char::from_u32(value).unwrap().encode_utf8(buf), style)
        }
    }

    fn expand(&self) -> Vec<Cell> {
        let mut cells = Vec::with_capacity(self.storage.codes.len());
        self.visit(|kind, text, style| {
            cells.push(Cell {
                annotation: super::Annotation::default(),
                kind,
                text: text.to_string(),
                style,
            });
        });
        cells
    }
}

impl Deref for Cells {
    type Target = [Cell];

    fn deref(&self) -> &[Cell] {
        if self.storage.expanded.get().is_none() {
            let _ = self.storage.expanded.set(self.expand());
        }
        self.storage.expanded.get().unwrap()
    }
}

impl DerefMut for Cells {
    fn deref_mut(&mut self) -> &mut [Cell] {
        if self.storage.expanded.get_mut().is_none() {
            let _ = self.storage.expanded.set(self.expand());
        }
        self.storage.expanded.get_mut().unwrap()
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
