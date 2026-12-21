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

    pub(super) fn apply(&mut self, params: &[u16], underline: &[Option<u8>]) {
        let mut i = 0;
        while i < params.len() {
            let p = params[i];
            i += 1;
            match p {
                0 => *self = Self::plain(),
                4 => {
                    self.underline = underline[i - 1].unwrap_or(1);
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
                53 => self.flags |= Self::OVERLINE,
                55 => self.flags &= !Self::OVERLINE,
                59 => self.underline_color = Color::Default,
                1..=3 | 5 => self.flags |= 1 << (p - 1),
                7..=9 => self.flags |= 1 << (p - 2),
                22 => self.flags &= !(Self::BOLD | Self::FAINT),
                23 | 25 => self.flags &= !(1 << (p - 21)),
                27..=29 => self.flags &= !(1 << (p - 22)),
                30..=37 => self.fg = Color::Indexed((p - 30) as u8),
                40..=47 => self.bg = Color::Indexed((p - 40) as u8),
                90..=97 => self.fg = Color::Indexed((p - 82) as u8),
                100..=107 => self.bg = Color::Indexed((p - 92) as u8),
                39 => self.fg = Color::Default,
                49 => self.bg = Color::Default,
                38 | 48 | 58 => {
                    // Do not interpret an incomplete color's components as attributes.
                    let tail = &params[i..];
                    let color = if tail.starts_with(&[5]) && tail.len() >= 2 {
                        i += 2;
                        if tail[1] > 255 {
                            continue;
                        }
                        Color::Indexed(tail[1] as u8)
                    } else if tail.starts_with(&[2]) && tail.len() >= 4 {
                        i += 4;
                        if tail[1] > 255 || tail[2] > 255 || tail[3] > 255 {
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
                _ => {}
            }
        }
    }
}
