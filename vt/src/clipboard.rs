//! OSC 52 and OSC 5522 negotiate clipboard access. The host decides whether to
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
            _ if wrap::clipboard_selector(targets.len() as u64) => "c",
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

pub(super) fn encode(data: &[u8], reply: &mut Vec<u8>) {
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

pub(super) fn decode(payload: &str) -> Option<Vec<u8>> {
    let mut data = Vec::with_capacity(payload.len() / 4 * 3);
    decode_into(payload, &mut data)?;
    Some(data)
}

// Callers discard the destination on any error.
fn decode_into(payload: &str, data: &mut Vec<u8>) -> Option<()> {
    let digits = payload.trim_end_matches('=');
    let padding = payload.len() - digits.len();
    if !wrap::base64_padding(padding as u64, (payload.len() % 4) as u64)
        || digits.len() % 4 == 1
    {
        return None;
    }
    let mut pending = 0;
    let mut bits = 0u16;
    for c in digits.bytes() {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = (bits << 6) | value as u16;
        pending += 6;
        if pending >= 8 {
            pending -= 8;
            data.push((bits >> pending) as u8);
        }
    }
    if bits & ((1 << pending) - 1) != 0 {
        return None;
    }
    Some(())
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
    Alias {
        target: String,
        names: Vec<String>,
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
        if !wrap::clipboard_packet(packet.len() as u64) || !packet.iter().all(|b| (32..=126).contains(b)) {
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
            "wdata" if mime.is_empty() => KittyOperation::Commit,
            "wdata" => {
                let Some(mime) = decoded_text(mime) else {
                    return Some(request);
                };
                if !wrap::mime_length(mime.len() as u64)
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
            "walias" => {
                let (Some(target), Some(names)) = (decoded_text(mime), decoded_text(payload))
                else {
                    return Some(request);
                };
                if !wrap::mime_length(target.len() as u64) {
                    return Some(request);
                }
                KittyOperation::Alias {
                    target,
                    names: names
                        .split_ascii_whitespace()
                        .filter(|s| wrap::alias_length(s.len() as u64))
                        .map(str::to_string)
                        .collect(),
                }
            }
            _ => return None,
        };
        Some(request)
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    fn response(&self, status: &str, mime: &str, data: &[u8], out: &mut Vec<u8>) {
        self.respond(status, mime, data, &[], out);
    }

    fn respond(&self, status: &str, mime: &str, data: &[u8], grant: &[u8], out: &mut Vec<u8>) {
        let op = if matches!(self.operation, KittyOperation::Read(_)) {
            "read"
        } else {
            "write"
        };
        out.extend_from_slice(format!("\x1b]5522;type={op}:status={status}").as_bytes());
        if status == "OK" && self.primary {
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
        if !grant.is_empty() {
            out.extend_from_slice(b":pw=");
            encode(grant, out);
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
        for part in data.chunks(4096) {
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

/// A host-approved representation. Aliases share storage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Content {
    pub mime: String,
    pub bytes: std::sync::Arc<Vec<u8>>,
}

pub enum Action {
    Read(KittyClipboard),
    /// Apply all representations atomically, then acknowledge the request.
    Write(KittyClipboard, Vec<Content>),
    Reply(Vec<u8>),
}

impl KittyClipboard {
    fn status(&self, status: &str) -> Vec<u8> {
        let mut out = Vec::new();
        self.response(status, "", &[], &mut out);
        out
    }

    pub fn deny(&self) -> Vec<u8> {
        self.status("EPERM")
    }

    /// Supply only the contents the host permits this program to read.
    pub fn read_contents(&self, available: &[Content]) -> Option<Vec<u8>> {
        self.read_with(available, &[])
    }

    fn read_with(&self, available: &[Content], grant: &[u8]) -> Option<Vec<u8>> {
        let KittyOperation::Read(types) = &self.operation else {
            return None;
        };
        let mut out = Vec::new();
        self.respond("OK", "", &[], grant, &mut out);
        if types.iter().any(|t| t == ".") {
            let mut listing = Vec::new();
            for item in available.iter().take(16) {
                if !wrap::listing_space(listing.len() as u64, item.mime.len() as u64) {
                    break;
                }
                if !listing.is_empty() {
                    listing.push(b' ');
                }
                listing.extend_from_slice(item.mime.as_bytes());
            }
            if !listing.is_empty() {
                listing.push(b'\n');
            }
            self.respond("DATA", ".", &listing, grant, &mut out);
        }
        for mime in types.iter().filter(|s| *s != "." && s.len() <= 256).take(4) {
            if let Some(item) = available.iter().find(|c| c.mime == *mime) {
                for part in item.bytes.chunks(4096) {
                    self.respond("DATA", mime, part, grant, &mut out);
                }
            }
        }
        self.respond("DONE", "", &[], grant, &mut out);
        Some(out)
    }
}

struct Write {
    request: KittyClipboard,
    entries: Vec<(String, Vec<u8>)>,
    aliases: Vec<(String, String)>,
    active: Option<usize>,
    used: usize,
    partial: String,
}

/// Per-PTY transaction state. Drop or reset it on disconnect and RIS.
pub struct Transactions {
    limit: usize,
    write: Option<Write>,
}

impl Transactions {
    pub fn new(limit: usize) -> Self {
        Self {
            limit: wrap::clipboard_limit(limit as u64) as usize,
            write: None,
        }
    }
    pub fn reset(&mut self) {
        self.write = None;
    }

    pub fn accept(&mut self, packet: KittyClipboard) -> Option<Action> {
        match packet.operation {
            KittyOperation::Read(_) => return Some(Action::Read(packet)),
            KittyOperation::Write => {
                self.write = Some(Write {
                    request: packet,
                    entries: Vec::new(),
                    aliases: Vec::new(),
                    active: None,
                    used: 0,
                    partial: String::new(),
                });
                return None;
            }
            _ => {}
        }
        let mut w = self.write.take()?;
        w.request.end = packet.end;
        match packet.operation {
            KittyOperation::Data { mime, base64 } => {
                if let Err(status) = w.append(mime, &base64, self.limit) {
                    return Some(Action::Reply(w.request.status(status)));
                }
            }
            KittyOperation::Alias { target, names } => {
                for name in names {
                    if let Some(item) = w.aliases.iter_mut().find(|(n, _)| n == &name) {
                        item.1 = target.clone();
                    } else if wrap::clipboard_slot(w.aliases.len() as u64) {
                        w.aliases.push((name, target.clone()));
                    }
                }
            }
            KittyOperation::Commit if w.partial.is_empty() => {
                let mut items: Vec<Content> = w
                    .entries
                    .into_iter()
                    .map(|(mime, bytes)| Content {
                        mime,
                        bytes: std::sync::Arc::new(bytes),
                    })
                    .collect();
                for (mime, target) in w.aliases {
                    if let Some(source) = items.iter().find(|item| item.mime == target) {
                        let bytes = source.bytes.clone();
                        if let Some(item) = items.iter_mut().find(|item| item.mime == mime) {
                            item.bytes = bytes;
                        } else {
                            items.push(Content { mime, bytes });
                        }
                    }
                }
                return Some(Action::Write(w.request, items));
            }
            _ => return Some(Action::Reply(w.request.status("EINVAL"))),
        }
        self.write = Some(w);
        None
    }
}

impl Write {
    fn append(&mut self, mime: String, chunk: &str, limit: usize) -> Result<(), &'static str> {
        let index = self.entries.iter().position(|(m, _)| *m == mime);
        if self.active != index || index.is_none() {
            if !self.partial.is_empty() {
                return Err("EINVAL");
            }
            if let Some(i) = index {
                self.entries[i].1.clear();
                self.active = Some(i);
            } else if wrap::clipboard_slot(self.entries.len() as u64) {
                self.active = Some(self.entries.len());
                self.entries.push((mime, Vec::new()));
            } else {
                self.active = None;
                return Ok(());
            }
        }
        self.partial.push_str(chunk);
        let n = self.partial.len() / 4 * 4;
        for block in self.partial.as_bytes()[..n].chunks_exact(4) {
            let dest = &mut self.entries[self.active.unwrap()].1;
            let before = dest.len();
            decode_into(std::str::from_utf8(block).unwrap(), dest).ok_or("EINVAL")?;
            self.used += dest.len() - before;
            if self.used > limit {
                return Err("EFBIG");
            }
        }
        self.partial.drain(..n);
        Ok(())
    }
}

impl KittyClipboard {
    fn metadata(&self, key: &str, max: usize) -> Option<Vec<u8>> {
        let text = std::str::from_utf8(&self.packet).ok()?;
        let value = text.split(';').next()?.split(':').rev().find_map(|field| {
            let (k, v) = field.split_once('=')?;
            (k == key).then_some(v)
        })?;
        let data = decode(value)?;
        (!data.is_empty() && data.len() <= max).then_some(data)
    }

    /// Untrusted label for a host prompt. It does not establish identity.
    pub fn requester(&self) -> Option<String> {
        let s = String::from_utf8(self.metadata("name", 256)?).ok()?;
        (!s.chars().any(char::is_control)).then_some(s)
    }

    /// The host must validate the grant, its scope, and its lifetime.
    pub fn grant(&self) -> Option<Vec<u8>> {
        self.metadata("pw", 128)
    }
}

impl super::Terminal {
    /// Announce approved targets for a user paste in private mode 5522.
    /// The host creates and consumes the one-time grant.
    pub fn clipboard_paste(
        &self,
        primary: bool,
        available: &[Content],
        grant: &[u8],
    ) -> Option<Vec<u8>> {
        if self.mode_enabled(true, 5522) != Some(true) || !wrap::grant_length(grant.len() as u64) {
            return None;
        }
        KittyClipboard {
            operation: KittyOperation::Read(vec![".".into()]),
            primary,
            id: String::new(),
            end: Terminator::St,
            packet: Vec::new(),
        }
        .read_with(available, grant)
    }
}
