//! Unicode 17.0 extended grapheme clusters, UAX #29 revision 47.
use super::properties::*;

pub(super) fn properties(ch: char) -> u8 {
    let cp = ch as u32;
    let syllable = wrap::hangul_index(cp);
    if syllable != 0 {
        return if (syllable - 1) % 28 == 0 { LV } else { LVT };
    }
    let i = PROPS.partition_point(|&(_, hi, _)| hi < cp);
    if i < PROPS.len() && PROPS[i].0 <= cp {
        PROPS[i].2
    } else {
        OTHER
    }
}

/// Streaming default extended grapheme boundaries. Start with a fresh state
/// for each text stream. The end of the stream is always a boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GraphemeState {
    previous: u8,
    odd_ri: bool,
    pictograph: bool,
    after_zwj: bool,
    consonant: bool,
    linked: bool,
}

impl GraphemeState {
    pub fn new() -> Self {
        Self {
            previous: CONTROL,
            odd_ri: false,
            pictograph: false,
            after_zwj: false,
            consonant: false,
            linked: false,
        }
    }

    /// Return true when a boundary precedes this scalar, including at start.
    pub fn push(&mut self, ch: char) -> bool {
        self.push_properties(properties(ch))
    }

    // Legacy cells can contain format controls attached while DEC 2027
    // was off. Treat them as ordinary bases when rebuilding display context.
    pub(super) fn push_cell(&mut self, ch: char) {
        let p = properties(ch);
        self.push_properties(if p & 15 == CONTROL { OTHER } else { p });
        // The display profile accepts an Indic linker after any stored
        // base. The public stream still requires a consonant under GB9c.
        if p & 64 != 0 {
            self.linked = true;
        }
    }

    fn push_properties(&mut self, p: u8) -> bool {
        let class = p & 15;
        let boundary = match (self.previous, class) {
            (CR, LF) => false,
            (CONTROL | CR | LF, _) | (_, CONTROL | CR | LF) => true,
            (L, L | V | LV | LVT) | (LV | V, V | T) | (LVT | T, T) => false,
            (_, EXTEND | ZWJ | SPACINGMARK) | (PREPEND, _) => false,
            _ if self.linked && p & 128 != 0 => false,
            _ if self.after_zwj && p & 16 != 0 => false,
            (REGIONAL_INDICATOR, REGIONAL_INDICATOR) => !self.odd_ri,
            _ => true,
        };
        self.odd_ri = class == REGIONAL_INDICATOR && !self.odd_ri;
        self.after_zwj = self.pictograph && class == ZWJ;
        self.pictograph = p & 16 != 0 || (self.pictograph && class == EXTEND);
        // GB9c needs a consonant followed by at least one linker, with any
        // number of Indic extenders or additional linkers in between.
        if p & 64 != 0 {
            self.linked = self.consonant;
        } else if p & 32 == 0 {
            self.consonant = p & 128 != 0;
            self.linked = false;
        }
        self.previous = class;
        boundary
    }
}
