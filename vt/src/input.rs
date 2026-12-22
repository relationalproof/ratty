//! Encode host input against the terminal's current output modes.
//! The caller owns the PTY and writes each returned sequence once.
use super::Terminal;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct InputModes {
    pub tracking: u16,
    pub format: u16,
    pub modify_other: bool,
}

/// Modifier bits shared by key and pointer events.
pub const SHIFT: u8 = 1;
pub const CTRL: u8 = 2;
pub const ALT: u8 = 4;
pub const SUPER: u8 = 8;
pub const CAPS_LOCK: u8 = 16;
pub const NUM_LOCK: u8 = 32;

impl Terminal {
    pub fn encode_focus(&self, focused: bool) -> &'static [u8] {
        if !self.modes.contains(&1004) {
            b""
        } else if focused {
            b"\x1b[I"
        } else {
            b"\x1b[O"
        }
    }

    /// Let the host request confirmation before pasting commands or an
    /// embedded frame terminator. Encoding never prompts or accesses a clipboard.
    pub fn paste_needs_confirmation(&self, bytes: &[u8]) -> bool {
        bytes.windows(6).any(|s| s == b"\x1b[201~")
            || (!self.modes.contains(&2004) && bytes.iter().any(|b| matches!(b, b'\r' | b'\n')))
    }

    /// Encode a paste already approved by the host. Replace terminal editing
    /// controls with spaces and preserve newlines inside bracketed pastes.
    pub fn encode_paste(&self, bytes: &[u8]) -> Vec<u8> {
        let bracketed = self.modes.contains(&2004);
        let mut out = Vec::with_capacity(bytes.len() + 12);
        if bracketed {
            out.extend_from_slice(b"\x1b[200~");
        }
        for &b in bytes {
            out.push(match b {
                0 | 3..=5 | 8 | 15 | 17..=19 | 21..=23 | 26..=28 | 127 => b' ',
                b'\n' if !bracketed => b'\r',
                _ => b,
            });
        }
        if bracketed {
            out.extend_from_slice(b"\x1b[201~");
        }
        out
    }

    pub fn keyboard_flags(&self) -> u8 {
        *self.keys.last().unwrap()
    }

    /// Let the host map wheel events to arrow keys on the alternate screen.
    pub fn alternate_scroll(&self) -> bool {
        self.is_alternate() && self.input.tracking == 0 && self.modes.contains(&1007)
    }
}
