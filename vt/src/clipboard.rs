//! OSC 52 only negotiates clipboard access. The host decides whether to
//! honor each event. No OS clipboard is read or modified by this module.
use super::Terminator;

const BASE64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Clipboard {
    Read(ClipboardQuery),
    Write { targets: String, data: Vec<u8> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardQuery {
    pub(super) targets: String,
    pub(super) terminator: Terminator,
}

impl ClipboardQuery {
    pub fn targets(&self) -> &str {
        &self.targets
    }

    /// Construct the reply only after the host approves reading the selection.
    pub fn reply(&self, data: &[u8]) -> Vec<u8> {
        let mut reply = format!("\x1b]52;{};", self.targets).into_bytes();
        for chunk in data.chunks(3) {
            let mut bits = 0u32;
            for (i, &b) in chunk.iter().enumerate() {
                bits |= (b as u32) << (16 - 8 * i);
            }
            for i in 0..4 {
                reply.push(if i > chunk.len() {
                    b'='
                } else {
                    BASE64[((bits >> (18 - i * 6)) & 63) as usize]
                });
            }
        }
        match self.terminator {
            Terminator::Bel => reply.push(7),
            Terminator::St => reply.extend_from_slice(b"\x1b\\"),
        }
        reply
    }
}

impl Clipboard {
    pub(super) fn parse(value: &str, terminator: Terminator) -> Option<Self> {
        let (targets, payload) = value.split_once(';')?;
        // The reference accepts a single selector. Other single-byte
        // destinations fall back to the standard clipboard.
        let targets = match targets {
            "p" | "s" => targets,
            _ if targets.len() <= 1 => "c",
            _ => return None,
        }
        .to_string();
        if payload == "?" {
            return Some(Self::Read(ClipboardQuery {
                targets,
                terminator,
            }));
        }
        let digits = payload.trim_end_matches('=');
        let padding = payload.len() - digits.len();
        if padding > 2 || (padding != 0 && payload.len() % 4 != 0) || digits.len() % 4 == 1 {
            return None;
        }
        let mut data = Vec::new();
        let mut pending = 0;
        let mut bits = 0u16;
        for c in digits.bytes() {
            bits = (bits << 6) | BASE64.iter().position(|&b| b == c)? as u16;
            pending += 6;
            if pending >= 8 {
                pending -= 8;
                data.push((bits >> pending) as u8);
            }
        }
        if bits & ((1 << pending) - 1) != 0 {
            return None;
        }
        Some(Self::Write { targets, data })
    }
}
