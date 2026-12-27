//! Encode host input against the terminal's current output modes.
//! The caller owns the PTY and writes each returned sequence once.
use super::Terminal;
pub use super::keyboard::{KeyAction, KeyEvent};
pub use super::keys::Key;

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
    /// Report a host theme change only when DEC mode 2031 is enabled.
    pub fn encode_color_scheme(&self, dark: bool) -> &'static [u8] {
        if !self.modes.contains(&2031) {
            b""
        } else if dark {
            b"\x1b[?997;1n"
        } else {
            b"\x1b[?997;2n"
        }
    }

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
            || (!self.modes.contains(&2004) && bytes.iter().any(|&b| wrap::paste_newline(b as u16)))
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
                _ => wrap::paste_line(b as u16, bracketed) as u8,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseAction {
    Press,
    Release,
    Motion,
}

/// Button numbers follow the host API. Buttons 4 through 7 are wheel events.
#[derive(Clone, Copy, Debug)]
pub struct MouseEvent {
    pub action: MouseAction,
    pub button: Option<u8>,
    pub mods: u8,
    /// Signed terminal-relative pixel coordinates, excluding window padding.
    pub x: i32,
    pub y: i32,
    pub any_button_pressed: bool,
}

/// Keep one encoder per pointer. Reset it when the host changes surfaces.
#[derive(Default)]
pub struct MouseEncoder {
    last: Option<(u16, u16)>,
}

impl MouseEncoder {
    pub fn reset(&mut self) {
        self.last = None;
    }

    /// Use the latest resize metrics. One pixel represents one cell if the
    /// host has supplied no metrics. Pixel mode passes through signed values.
    pub fn encode(&mut self, terminal: &Terminal, event: MouseEvent) -> Vec<u8> {
        use MouseAction::*;
        let MouseEvent {
            action,
            button,
            mods,
            x,
            y,
            any_button_pressed,
        } = event;
        let mode = &terminal.input;
        let enabled = match mode.tracking {
            9 => action == Press && wrap::x10_button(button.unwrap_or(0) as u16),
            1000 => action != Motion,
            1002 => button.is_some(),
            1003 => true,
            _ => false,
        };
        if !enabled {
            return Vec::new();
        }
        let (w, h, _) = terminal.metrics.unwrap_or((1, 1, terminal.cols));
        let axis = |position: i32, pixels: u32, count: u16| {
            assert!(count > 0);
            let size = wrap::pixel_divisor(pixels);
            let outside = position < 0 || position as u32 > size.saturating_mul(count as u32);
            let index = (position.max(0) as u32 / size).min(u16::MAX as u32);
            (wrap::report_cell(index as u16, count), outside)
        };
        let (col, out_x) = axis(x, w, terminal.cols);
        let (row, out_y) = axis(y, h, terminal.rows);
        if (out_x || out_y)
            && !wrap::report_outside(action == Release, mode.tracking, any_button_pressed)
        {
            return Vec::new();
        }
        if wrap::repeated_motion(action == Motion, mode.format, self.last == Some((col, row))) {
            return Vec::new();
        }
        self.last = Some((col, row));
        let sgr = wrap::mouse_sgr(mode.format);
        let mut code = match button {
            _ if action == Release && !sgr => 3,
            None => 3,
            Some(n) => match wrap::mouse_button(n as u16) {
                255 => return Vec::new(),
                code => code as u8,
            },
        };
        if mode.tracking != 9 {
            code |= (mods & SHIFT) << 2 | (mods & ALT) << 1 | (mods & CTRL) << 3;
        }
        if action == Motion {
            code |= 32;
        }
        let end = if action == Release { 'm' } else { 'M' };
        match mode.format {
            1006 => format!("\x1b[<{code};{col};{row}{end}").into_bytes(),
            1016 => format!("\x1b[<{code};{x};{y}{end}").into_bytes(),
            1015 => format!("\x1b[{};{col};{row}M", code + 32).into_bytes(),
            1005 => {
                let mut s = String::from("\x1b[M");
                for v in [code as u16, col, row] {
                    let Some(c) = char::from_u32(wrap::mouse_offset(v)) else {
                        return Vec::new();
                    };
                    s.push(c);
                }
                s.into_bytes()
            }
            _ if wrap::legacy_mouse(col, row) => {
                vec![27, 91, 77, 32 + code, 32 + col as u8, 32 + row as u8]
            }
            _ => Vec::new(),
        }
    }
}
