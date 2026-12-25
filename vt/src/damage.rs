//! Row damage in display order. The first 64 rows need no allocation.
//! Only visible rows can have a set bit, even after a height decrease.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Damage {
    first: u64,
    rest: Vec<u64>,
}

impl Damage {
    pub fn empty(rows: u16) -> Self {
        Self {
            first: 0,
            rest: vec![0; (rows as usize - 1) / 64],
        }
    }

    pub fn full(rows: u16) -> Self {
        let mut damage = Self {
            first: 0,
            rest: Vec::new(),
        };
        damage.reset(rows);
        damage
    }

    pub fn reset(&mut self, rows: u16) {
        let last = (rows - 1) / 64;
        let count = wrap::damage_span(rows, last * 64);
        let tail = u64::MAX >> (64 - count);
        if last == 0 {
            self.first = tail;
            self.rest.clear();
        } else {
            self.first = u64::MAX;
            self.rest.resize(last as usize, u64::MAX);
            self.rest.fill(u64::MAX);
            self.rest[last as usize - 1] = tail;
        }
    }

    fn word(&mut self, index: usize) -> &mut u64 {
        if index == 0 {
            &mut self.first
        } else {
            &mut self.rest[index - 1]
        }
    }

    pub fn mark(&mut self, row: usize) {
        *self.word(row / 64) |= 1 << (row % 64);
    }

    pub fn contains(&self, row: u16) -> bool {
        let word = if row < 64 {
            self.first
        } else {
            self.rest[row as usize / 64 - 1]
        };
        word & (1 << (row % 64)) != 0
    }

    pub fn mark_range(&mut self, top: u16, bottom: u16) {
        let first = top as usize / 64;
        let last = bottom as usize / 64;
        let low = u64::MAX << (top % 64);
        let high = u64::MAX >> wrap::damage_shift(bottom % 64);
        if first == last {
            *self.word(first) |= low & high;
        } else {
            *self.word(first) |= low;
            self.rest[first..last - 1].fill(u64::MAX);
            self.rest[last - 1] |= high;
        }
    }

    pub fn visit(&mut self, mut visit: impl FnMut(u16)) {
        fn drain(word: &mut u64, base: u16, visit: &mut impl FnMut(u16)) {
            while *word != 0 {
                visit(base + word.trailing_zeros() as u16);
                *word &= *word - 1;
            }
        }
        drain(&mut self.first, 0, &mut visit);
        for (i, word) in self.rest.iter_mut().enumerate() {
            drain(word, (i as u16 + 1) * 64, &mut visit);
        }
    }
}
