//! Keep palette references distinct from resolved RGB values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Color {
    Default,
    Indexed(u8),
    Rgb(u8, u8, u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Style {
    pub fg: Color,
    pub bg: Color,
    pub flags: u16,
    pub underline_color: Color,
    /// SGR 4 subparameter, from 0 (off) through 5 (dashed).
    pub underline: u8,
}

impl Style {
    pub const BOLD: u16 = 1;
    pub const FAINT: u16 = 2;
    pub const ITALIC: u16 = 4;
    pub const UNDERLINE: u16 = 8;
    pub const BLINK: u16 = 16;
    pub const INVERSE: u16 = 32;
    pub const HIDDEN: u16 = 64;
    pub const STRIKE: u16 = 128;
    pub const OVERLINE: u16 = 256;

    pub fn plain() -> Self {
        Self {
            fg: Color::Default,
            bg: Color::Default,
            flags: 0,
            underline_color: Color::Default,
            underline: 0,
        }
    }

    pub(super) fn apply(&mut self, params: &[u16], colons: u32) {
        let mut i = 0;
        while i < params.len() {
            // A set bit joins this field to the next one. Keep malformed
            // subparameters inside their group so later attributes still apply.
            let group = if colons == 0 { 0 } else { (colons >> i).trailing_ones() as usize };
            let p = params[i];
            i += 1;
            if group > params.len() - i {
                break;
            }
            if group != 0 && !wrap::sgr_group(p) {
                i += group;
                continue;
            }
            match p {
                0 => *self = Self::plain(),
                4 if group > 1 => i += group,
                4 => {
                    self.underline = if group == 0 {
                        1
                    } else {
                        let variant = params[i];
                        i += group;
                        wrap::underline_variant(variant) as u8
                    };
                    if self.underline == 0 {
                        self.flags &= !Self::UNDERLINE;
                    } else {
                        self.flags |= Self::UNDERLINE;
                    }
                }
                24 => {
                    self.underline = 0;
                    self.flags &= !Self::UNDERLINE;
                }
                59 => self.underline_color = Color::Default,
                _ if wrap::sgr_foreground(p) => self.fg = Color::Indexed(wrap::ansi_palette(p) as u8),
                _ if wrap::sgr_background(p) => self.bg = Color::Indexed(wrap::ansi_palette(p) as u8),
                39 => self.fg = Color::Default,
                49 => self.bg = Color::Default,
                _ if wrap::sgr_extended(p) => {
                    // Do not interpret an incomplete color's components as attributes.
                    let tail = &params[i..];
                    let kind = tail.first().copied().unwrap_or(0) as u64;
                    let color = if group != 0 {
                        i += group;
                        match &tail[..group] {
                            [5, index] => Color::Indexed(*index as u8),
                            // The optional color space field can be empty.
                            [2, r, g, b] | [2, _, r, g, b] => {
                                Color::Rgb(*r as u8, *g as u8, *b as u8)
                            }
                            _ => continue,
                        }
                    } else if wrap::indexed_fields(kind, tail.len() as u64) {
                        i += 2;
                        if !wrap::indexed_color(tail[1]) {
                            continue;
                        }
                        Color::Indexed(tail[1] as u8)
                    } else if wrap::rgb_fields(kind, tail.len() as u64) {
                        i += 4;
                        if !wrap::rgb_color(tail[1], tail[2], tail[3]) {
                            continue;
                        }
                        Color::Rgb(tail[1] as u8, tail[2] as u8, tail[3] as u8)
                    } else {
                        break;
                    };
                    match p {
                        38 => self.fg = color,
                        48 => self.bg = color,
                        _ => self.underline_color = color,
                    }
                }
                _ => {
                    self.flags &= !wrap::sgr_clear(p);
                    self.flags |= wrap::sgr_set(p);
                }
            }
        }
    }
}

impl Style {
    /// DECRQSS uses colon-separated extended colors and omits underline color.
    pub(super) fn report(self) -> String {
        let mut out = "0".to_string();
        for (flag, code) in [
            (Self::BOLD, ";1"),
            (Self::FAINT, ";2"),
            (Self::ITALIC, ";3"),
            (Self::UNDERLINE, ";4"),
            (Self::OVERLINE, ";53"),
            (Self::BLINK, ";5"),
            (Self::INVERSE, ";7"),
            (Self::HIDDEN, ";8"),
            (Self::STRIKE, ";9"),
        ] {
            if self.flags & flag != 0 {
                out.push_str(code);
                if flag == Self::UNDERLINE && self.underline > 1 {
                    out.push_str(&format!(":{}", self.underline));
                }
            }
        }
        for (color, base) in [(self.fg, 30u8), (self.bg, 40)] {
            let value = match color {
                Color::Default => continue,
                Color::Indexed(i) if i < 16 => {
                    format!(";{}", base + wrap::palette_offset(i as u16) as u8)
                }
                Color::Indexed(i) => format!(";{}:5:{i}", base + 8),
                Color::Rgb(r, g, b) => format!(";{}:2::{r}:{g}:{b}", base + 8),
            };
            out.push_str(&value);
        }
        out.push('m');
        out
    }
}
