//! OSC 52 and OSC 5522 only negotiates clipboard access. The host decides whether to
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
        encode(data, &mut reply);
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
        Some(Self::Write {
            targets,
            data: decode(payload)?,
        })
    }
}

fn encode(data: &[u8], reply: &mut Vec<u8>) {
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
}

fn decode(payload: &str) -> Option<Vec<u8>> {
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
    Some(data)
}

/// Host-facing operations for the bounded OSC 5522 profile.
#[derive(Debug, PartialEq, Eq)]
pub enum KittyOperation {
    Read(Vec<String>),
    Write,
    /// Concatenate fragments per MIME type before decoding the stream.
    Data {
        mime: String,
        base64: String,
    },
    Commit,
    /// Discard the entire pending transaction, including any previous fragments.
    Abort,
}

#[derive(Debug, PartialEq, Eq)]
pub struct KittyClipboard {
    pub operation: KittyOperation,
    pub primary: bool,
    id: String,
    pub(super) end: Terminator,
    pub(super) packet: Vec<u8>,
}

fn decoded_text(s: &str) -> Option<String> {
    if s.len() % 4 != 0 {
        return None;
    }
    String::from_utf8(decode(s)?).ok()
}

impl KittyClipboard {
    pub(super) fn parse(packet: &[u8], end: Terminator) -> Option<Self> {
        let mut request = Self {
            operation: KittyOperation::Abort,
            primary: false,
            id: String::new(),
            end,
            packet: packet.to_vec(),
        };
        if packet.len() > 4091 || !packet.iter().all(|b| (32..=126).contains(b)) {
            return Some(request);
        }
        let text = std::str::from_utf8(packet).ok()?;
        let (metadata, payload) = text.split_once(';').unwrap_or((text, ""));
        let mut op = "";
        let mut mime = "";
        for field in metadata.split(':') {
            let (key, value) = field.split_once('=')?;
            match key {
                "type" => op = value,
                "loc" => request.primary = value == "primary",
                "id" => {
                    request.id = value
                        .chars()
                        .filter(|c| c.is_ascii_alphanumeric() || "-_+.".contains(*c))
                        .take(512)
                        .collect()
                }
                "mime" => mime = value,
                _ => {}
            }
        }
        request.operation = match op {
            "read" => KittyOperation::Read(
                decoded_text(payload)?
                    .split_ascii_whitespace()
                    .map(str::to_string)
                    .collect(),
            ),
            "write" => KittyOperation::Write,
            "wdata" if mime.is_empty() && payload.is_empty() => KittyOperation::Commit,
            "wdata" => {
                let Some(mime) = decoded_text(mime) else {
                    return Some(request);
                };
                if mime.is_empty()
                    || mime.len() > 256
                    || mime.chars().any(|c| c.is_control())
                    || !payload.bytes().all(|c| BASE64.contains(&c) || c == b'=')
                {
                    return Some(request);
                }
                KittyOperation::Data {
                    mime,
                    base64: payload.to_string(),
                }
            }
            "walias" => KittyOperation::Abort,
            _ => return None,
        };
        Some(request)
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    fn response(&self, status: &str, mime: &str, data: &[u8], out: &mut Vec<u8>) {
        let op = if matches!(self.operation, KittyOperation::Read(_)) {
            "read"
        } else {
            "write"
        };
        out.extend_from_slice(format!("\x1b]5522;type={op}:status={status}").as_bytes());
        if self.primary {
            out.extend_from_slice(b":loc=primary");
        }
        if !self.id.is_empty() {
            out.extend_from_slice(b":id=");
            out.extend_from_slice(self.id.as_bytes());
        }
        if !mime.is_empty() {
            out.extend_from_slice(b":mime=");
            encode(mime.as_bytes(), out);
        }
        if !data.is_empty() {
            out.push(b';');
            encode(data, out);
        }
        match self.end {
            Terminator::Bel => out.push(7),
            Terminator::St => out.extend_from_slice(b"\x1b\\"),
        }
    }

    /// Answer a read with one approved MIME type. An empty result has no DATA packets.
    pub fn read_reply(&self, mime: &str, data: &[u8]) -> Option<Vec<u8>> {
        let KittyOperation::Read(types) = &self.operation else {
            return None;
        };
        if !types.iter().any(|s| s == mime) || mime.len() > 256 {
            return None;
        }
        let mut out = Vec::new();
        self.response("OK", "", &[], &mut out);
        for part in data.chunks(2048) {
            self.response("DATA", mime, part, &mut out);
        }
        self.response("DONE", "", &[], &mut out);
        Some(out)
    }

    /// Reply using the original write request after the host commits or refuses it.
    pub fn write_reply(&self, accepted: bool) -> Option<Vec<u8>> {
        if self.operation != KittyOperation::Write {
            return None;
        }
        let mut out = Vec::new();
        self.response(if accepted { "DONE" } else { "EPERM" }, "", &[], &mut out);
        Some(out)
    }
}
