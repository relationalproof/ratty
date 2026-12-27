//! Host key encoding for the Linux terminal profile.
use super::{Terminal, input::*};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAction {
    Press,
    Repeat,
    Release,
}

/// The host resolves the layout and input method. Text is the committed
/// string, which can contain more than one scalar. The unshifted value
/// identifies the logical key even when no text was committed.
#[derive(Clone, Copy, Debug)]
pub struct KeyEvent<'a> {
    pub key: Key,
    pub action: KeyAction,
    pub mods: u8,
    pub consumed: u8,
    pub composing: bool,
    pub unshifted: Option<char>,
    pub text: &'a str,
}

impl<'a> KeyEvent<'a> {
    pub fn press(key: Key, text: &'a str) -> Self {
        Self {
            key,
            action: KeyAction::Press,
            mods: 0,
            consumed: 0,
            composing: false,
            unshifted: key.base(),
            text,
        }
    }

    fn binding(self) -> u8 {
        let used = if self.text.is_empty() {
            0
        } else {
            self.consumed
        };
        self.mods & !used & 15
    }
}

impl Key {
    fn base(self) -> Option<char> {
        let n = self.0;
        let c = match self {
            Key(1..=5) => b"\x60\\[],"[n as usize - 1],
            Key(6..=15 | 20..=45) => wrap::physical_ascii(n as u16) as u8,
            Key::EQUAL => b'=',
            Key(46..=50) => b"-.';/"[n as usize - 46],
            Key::NUMPAD_EQUAL => b'=',
            Key::NUMPAD_ENTER => return None,
            Key::SPACE => b' ',
            Key::TAB => b'\t',
            _ => self.pad()?.0,
        };
        Some(c as char)
    }

    // Numeric value followed by its SS3 application keypad suffix.
    fn pad(self) -> Option<(u8, char)> {
        Some(match self {
            Key(80..=89) => {
                let digit = wrap::keypad_digit(self.0 as u16) as u8;
                (digit, (digit + 64) as char)
            }
            Key::NUMPAD_ADD => (b'+', 'k'),
            Key::NUMPAD_SUBTRACT => (b'-', 'm'),
            Key::NUMPAD_DECIMAL => (b'.', 'n'),
            Key::NUMPAD_DIVIDE => (b'/', 'o'),
            Key::NUMPAD_MULTIPLY => (b'*', 'j'),
            Key::NUMPAD_ENTER => (b'\r', 'M'),
            _ => return None,
        })
    }

    fn cursor(self) -> Option<char> {
        Some(match self {
            Key::ARROW_UP | Key::NUMPAD_UP => 'A',
            Key::ARROW_DOWN | Key::NUMPAD_DOWN => 'B',
            Key::ARROW_RIGHT | Key::NUMPAD_RIGHT => 'C',
            Key::ARROW_LEFT | Key::NUMPAD_LEFT => 'D',
            Key::NUMPAD_BEGIN => 'E',
            Key::END | Key::NUMPAD_END => 'F',
            Key::HOME | Key::NUMPAD_HOME => 'H',
            _ => return None,
        })
    }

    fn tilde(self) -> Option<u32> {
        Some(match self {
            Key::INSERT | Key::NUMPAD_INSERT => 2,
            Key::DELETE | Key::NUMPAD_DELETE => 3,
            Key::PAGE_UP | Key::NUMPAD_PAGE_UP => 5,
            Key::PAGE_DOWN | Key::NUMPAD_PAGE_DOWN => 6,
            Key::HELP => 28,
            Key::CONTEXT_MENU => 29,
            Key::F3 => 13,
            Key(125..=145) => [
                15, 17, 18, 19, 20, 21, 23, 24, 25, 26, 28, 29, 31, 32, 33, 34, 42, 43, 44, 45, 46,
            ][self.0 as usize - 125],
            _ => return None,
        })
    }
}

// CSI modifier numbering uses Alt before Ctrl and reserves two bits
// between Super and the lock keys.
fn modifier(mods: u8) -> u8 {
    1 + ((mods & (SHIFT | SUPER)) | (mods & ALT) >> 1 | (mods & CTRL) << 1 | (mods & 48) << 2)
}

fn control(e: KeyEvent<'_>) -> Option<u8> {
    if e.mods & (CTRL | SUPER) != CTRL {
        return None;
    }
    let mut c = if e.text.len() == 1 {
        e.text.as_bytes()[0]
    } else if e.mods & SHIFT == 0 {
        e.key.base()? as u8
    } else {
        return None;
    };
    if e.mods & SHIFT != 0 && (c.is_ascii_uppercase() || c == b'@') {
        return None;
    }
    if c.is_ascii_uppercase() {
        if let Some(base) = e.unshifted {
            c = u8::try_from(base).ok()?;
        }
    }
    Some(match c {
        b' ' | b'2' | b'@' => 0,
        b'/' | b'_' => 31,
        b'0' | b'1' | b'9' => c,
        b'3'..=b'7' => wrap::control_digit(c as u16) as u8,
        b'8' | b'?' => 127,
        b'\\' | b']' | b'^' => c & 31,
        b'~' => 30,
        b'a'..=b'z' if c != b'i' && c != b'm' => c & 31,
        _ => return None,
    })
}

fn prefixed(alt: bool, byte: u8) -> Vec<u8> {
    if alt { vec![27, byte] } else { vec![byte] }
}

impl Terminal {
    fn function_key(&self, e: KeyEvent<'_>) -> Option<Vec<u8>> {
        let k = e.key;
        let mods = e.mods & 15;
        let m = modifier(mods);
        if let Some((normal, suffix)) = k.pad() {
            return Some(if !self.modes.contains(&66) || self.modes.contains(&1035) {
                vec![normal]
            } else if mods == 0 {
                vec![27, b'O', suffix as u8]
            } else {
                format!("\x1bO{m}{suffix}").into_bytes()
            });
        }
        if let Some(end) = k.cursor() {
            return Some(if mods == 0 {
                vec![
                    27,
                    if self.modes.contains(&1) { b'O' } else { b'[' },
                    end as u8,
                ]
            } else {
                format!("\x1b[1;{m}{end}").into_bytes()
            });
        }
        if (121..=124).contains(&k.0) && (mods == 0 || k != Key::F3) {
            let end = (b'P' + (k.0 - 121)) as char;
            return Some(if mods == 0 {
                vec![27, b'O', end as u8]
            } else {
                format!("\x1b[1;{m}{end}").into_bytes()
            });
        }
        if let Some(code) = k.tilde() {
            return Some(
                if mods == 0 {
                    format!("\x1b[{code}~")
                } else {
                    format!("\x1b[{code};{m}~")
                }
                .into_bytes(),
            );
        }
        let byte = match k {
            Key::BACKSPACE => 127,
            Key::ENTER => 13,
            Key::ESCAPE => 27,
            Key::TAB => 9,
            _ => return None,
        };
        if k != Key::TAB && !e.text.is_empty() && !single_control(e.text) {
            return (k == Key::BACKSPACE).then(Vec::new);
        }
        if k == Key::BACKSPACE && (!self.input.modify_other || matches!(mods, 0 | CTRL)) {
            let swap = self.modes.contains(&67) && matches!(mods, 0 | CTRL);
            let bs = (mods & CTRL != 0) ^ swap;
            return Some(prefixed(mods & ALT != 0, if bs { 8 } else { 127 }));
        }
        if mods == 0 || (mods == ALT && !self.input.modify_other) {
            return Some(prefixed(mods == ALT, byte));
        }
        if mods == SHIFT && k == Key::TAB && !self.input.modify_other {
            return Some(b"\x1b[Z".to_vec());
        }
        Some(format!("\x1b[27;{m};{byte}~").into_bytes())
    }

    /// Return bytes for the live PTY. An empty result suppresses the event.
    pub fn encode_key(&self, event: KeyEvent<'_>) -> Vec<u8> {
        let flags = self.keyboard_flags();
        if flags != 0 {
            return kitty(event, flags);
        }
        if event.action == KeyAction::Release || event.composing {
            return Vec::new();
        }
        if let Some(bytes) = self.function_key(event) {
            return bytes;
        }
        let text = event.text;
        let mods = event.mods & 15;
        let alt = event.binding() & ALT != 0;
        let mut chars = text.chars();
        let single = chars.next().filter(|_| chars.next().is_none());
        if self.input.modify_other && mods != 0 {
            if let Some(c) = single {
                if mods != SHIFT || ('@'..='\u{7f}').contains(&c) || c == ' ' {
                    return format!("\x1b[27;{};{}~", modifier(mods), c as u32).into_bytes();
                }
            }
        }
        if let Some(byte) = control(event) {
            return prefixed(alt, byte);
        }
        if mods & CTRL != 0 {
            if let Some(mut c) = single {
                let mut active = mods & 7;
                if active & SHIFT != 0 {
                    c = c.to_ascii_lowercase();
                }
                if Some(c) != event.unshifted {
                    active &= !SHIFT;
                }
                return format!("\x1b[{};{}u", c as u32, modifier(active)).into_bytes();
            }
        }
        if alt && self.modes.contains(&1036) {
            if text.is_empty() {
                return event
                    .unshifted
                    .map_or_else(Vec::new, |c| format!("\x1b{c}").into_bytes());
            }
            return format!("\x1b{text}").into_bytes();
        }
        text.as_bytes().to_vec()
    }
}

fn single_control(text: &str) -> bool {
    text.len() == 1 && text.as_bytes()[0].is_ascii_control()
}

/// Return the primary code, final byte, and modifier-key classification.
fn kitty_code(event: KeyEvent<'_>) -> Option<(u32, char, bool)> {
    let k = event.key;
    let n = k.0 as u32;
    let code = match k {
        Key::ESCAPE => 27,
        Key::ENTER => 13,
        Key::TAB => 9,
        Key::BACKSPACE => 127,
        Key::CAPS_LOCK => 57358,
        Key::SCROLL_LOCK => 57359,
        Key::NUM_LOCK => 57360,
        Key::PRINT_SCREEN => 57361,
        Key::PAUSE => 57362,
        Key(121..=124) if k != Key::F3 => return Some((1, (b'P' + (k.0 - 121)) as char, false)),
        Key(80..=89 | 133..=145) => wrap::kitty_number(k.0 as u16) as u32,
        Key::NUMPAD_DECIMAL => 57409,
        Key::NUMPAD_DIVIDE => 57410,
        Key::NUMPAD_MULTIPLY => 57411,
        Key::NUMPAD_SUBTRACT => 57412,
        Key::NUMPAD_ADD => 57413,
        Key::NUMPAD_ENTER => 57414,
        Key::NUMPAD_EQUAL => 57415,
        Key::NUMPAD_SEPARATOR => 57416,
        Key(109..=119) => [
            57419, 57420, 57418, 57417, 57427, 57423, 57424, 57425, 57426, 57421, 57422,
        ][n as usize - 109],
        Key::SHIFT_LEFT | Key::SHIFT_RIGHT => 57441 + 6 * (n - 61),
        Key::CONTROL_LEFT | Key::CONTROL_RIGHT => 57442 + 6 * (n - 56),
        Key::ALT_LEFT | Key::ALT_RIGHT => 57443 + 6 * (n - 51),
        Key::META_LEFT | Key::META_RIGHT => 57444 + 6 * (n - 59),
        Key::CONTEXT_MENU | Key::HELP => event.unshifted? as u32,
        _ => {
            if let Some(c) = k.cursor() {
                return Some((1, c, false));
            }
            if let Some(value) = k.tilde() {
                return Some((value, '~', false));
            }
            event.unshifted? as u32
        }
    };
    Some((
        code,
        'u',
        matches!(
            k,
            Key::CAPS_LOCK
                | Key::NUM_LOCK
                | Key::ALT_LEFT
                | Key::ALT_RIGHT
                | Key::CONTROL_LEFT
                | Key::CONTROL_RIGHT
                | Key::SHIFT_LEFT
                | Key::SHIFT_RIGHT
                | Key::META_LEFT
                | Key::META_RIGHT
        ),
    ))
}

fn kitty(e: KeyEvent<'_>, flags: u8) -> Vec<u8> {
    const REPORT_EVENTS: u8 = 2;
    const REPORT_ALTERNATES: u8 = 4;
    const REPORT_ALL: u8 = 8;
    const REPORT_TEXT: u8 = 16;
    let events = flags & REPORT_EVENTS != 0;
    let all = flags & REPORT_ALL != 0;
    let release = e.action == KeyAction::Release;
    let simple = matches!(e.key, Key::ENTER | Key::TAB | Key::BACKSPACE);
    if release && !wrap::release_allowed(events, all, simple) {
        return Vec::new();
    }
    let entry = kitty_code(e);
    if e.composing && !matches!(entry, Some((_, _, true))) {
        return Vec::new();
    }
    if !e.text.is_empty() && !single_control(e.text) {
        if e.key == Key::BACKSPACE {
            return Vec::new();
        }
        if e.key == Key::ENTER {
            return e.text.as_bytes().to_vec();
        }
    }
    if !all && e.binding() == 0 && !e.composing {
        if simple {
            return vec![if e.key == Key::TAB {
                9
            } else if e.key == Key::ENTER {
                13
            } else {
                127
            }];
        }
        if !release && !e.text.is_empty() && !e.text.chars().any(|c| c.is_ascii_control()) {
            return e.text.as_bytes().to_vec();
        }
    }
    let Some((code, end, is_modifier)) = entry else {
        return if release {
            Vec::new()
        } else {
            e.text.as_bytes().to_vec()
        };
    };
    if is_modifier && !all {
        return Vec::new();
    }
    let m = modifier(e.mods);
    let kind = match e.action {
        KeyAction::Press => 1,
        KeyAction::Repeat => 2,
        KeyAction::Release => 3,
    };
    if end != 'u' && end != '~' {
        return if events {
            format!("\x1b[1;{m}:{kind}{end}")
        } else if m > 1 {
            format!("\x1b[1;{m}{end}")
        } else {
            format!("\x1b[{end}")
        }
        .into_bytes();
    }
    let mut seq = format!("\x1b[{code}");
    if flags & REPORT_ALTERNATES != 0 && wrap::kitty_alternate(code) {
        let mut chars = e.text.chars();
        let first = chars.next();
        let shifted = first.filter(|&c| c as u32 != code && e.mods & SHIFT != 0);
        if let Some(c) = shifted {
            seq.push_str(&format!(":{}", c as u32));
        }
        if let Some(base) = e.key.base() {
            if base as u32 != code && Some(base) != first && chars.next().is_none() {
                if shifted.is_none() {
                    seq.push(':');
                }
                seq.push_str(&format!(":{}", base as u32));
            }
        }
    }
    let report_kind = events && kind > 1;
    if report_kind || m > 1 {
        seq.push_str(&format!(";{m}"));
        if report_kind {
            seq.push_str(&format!(":{kind}"));
        }
    }
    if flags & REPORT_TEXT != 0 && !release && e.mods & (ALT | CTRL | SUPER) == 0 {
        for (i, c) in e.text.chars().filter(|c| !c.is_ascii_control()).enumerate() {
            if i == 0 && !report_kind && m == 1 {
                seq.push(';');
            }
            seq.push(if i == 0 { ';' } else { ':' });
            seq.push_str(&(c as u32).to_string());
        }
    }
    seq.push(end);
    seq.into_bytes()
}
