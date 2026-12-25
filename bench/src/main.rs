//! Ratty adapter for the shared, headless measurement protocol.
mod driver;
use driver::{COLS, ROWS, field};
use osc7501::{Capabilities, Message};
use ratty_vt::clipboard::{Action, Content, Transactions};
use ratty_vt::input::*;
use ratty_vt::{CellKind, Clipboard, Color, Event, Selection, Style, Terminal, TextPoint};

fn color(c: Color) -> u32 {
    match c {
        Color::Default => 256,
        Color::Indexed(i) => i as u32,
        Color::Rgb(r, g, b) => u32::from_be_bytes([1, r, g, b]),
    }
}

use ratty_vt::graphics::ImageSurface;
struct Engine(
    Terminal,
    MouseEncoder,
    Transactions,
    Option<ImageSurface>,
    Vec<u8>,
    Vec<Vec<u8>>,
);

impl Engine {
    fn new(history: usize) -> Self {
        let mut terminal = Terminal::with_ghostty_history(COLS, ROWS, history).unwrap();
        terminal.set_clipboard_host(true);
        Self(
            terminal,
            MouseEncoder::default(),
            Transactions::new(64 << 20),
            None,
            Vec::new(),
            Vec::new(),
        )
    }

    fn resize(&mut self, dims: [u16; 4], trace: &mut Vec<u8>) {
        self.1.reset();
        assert!(
            self.0
                .resize_with_pixels(dims[0], dims[1], dims[2] as u32, dims[3] as u32)
        );
        self.events(trace);
    }

    fn feed(&mut self, mut bytes: &[u8], trace: &mut Vec<u8>) {
        self.1.reset();
        while !bytes.is_empty() {
            let n = self.0.feed(bytes);
            bytes = &bytes[n..];
            self.events(trace);
        }
    }

    fn events(&mut self, trace: &mut Vec<u8>) {
        for event in self.0.take_events() {
            match event {
                Event::Clipboard(Clipboard::Read(query)) => {
                    trace.push(b'P');
                    field(trace, &query.reply(b"ratty"));
                }
                Event::Clipboard(Clipboard::Write { targets, data }) => {
                    trace.push(b'W');
                    field(trace, targets.as_bytes());
                    field(trace, &data);
                }
                Event::KittyClipboard(packet) => {
                    let Some(action) = self.2.accept(packet) else {
                        continue;
                    };
                    let reply = match action {
                        Action::Read(q) => q
                            .read_contents(&[Content {
                                mime: "text/plain".to_string(),
                                bytes: std::sync::Arc::new(b"ratty".to_vec()),
                            }])
                            .unwrap(),
                        Action::Write(q, items) => {
                            trace.push(b'W');
                            field(trace, if q.primary { b"p" } else { b"c" });
                            field(
                                trace,
                                items.first().map_or(&[][..], |item| item.bytes.as_slice()),
                            );
                            q.write_reply(true).unwrap()
                        }
                        Action::Reply(data) => data,
                    };
                    trace.push(b'P');
                    field(trace, &reply);
                }
                Event::PtyWrite(data) => {
                    trace.push(b'P');
                    field(trace, &data);
                }
                // RIS clears both host indicators through a single Ratty event.
                Event::Reset => {
                    self.2.reset();
                    trace.push(b'G');
                    field(trace, b"0");
                    trace.push(b'C');
                    field(trace, b"");
                }
                Event::Bell => trace.push(b'B'),
                Event::Progress(value) => {
                    trace.push(b'G');
                    field(trace, value.as_bytes());
                }
                Event::SynchronizedOutput(on) => trace.push(if on { b'H' } else { b'R' }),
                Event::WorkingDirectory(path) => {
                    trace.push(b'D');
                    field(trace, path.as_bytes());
                }
                Event::Title(title) => {
                    trace.push(b'T');
                    field(trace, title.as_bytes());
                }
                Event::ProgramStatus(message, end) => match message {
                    Message::Query => {
                        trace.push(b'P');
                        let reply = Message::Reply(Capabilities::default());
                        field(trace, &osc7501::encode(&reply, end).unwrap());
                    }
                    Message::Clear(id) => {
                        trace.push(b'C');
                        field(trace, id.unwrap_or_default().as_bytes());
                    }
                    Message::Report(r) => {
                        trace.push(b'S');
                        field(trace, r.state.name().as_bytes());
                        field(trace, r.kind.map(|k| k.name()).unwrap_or("").as_bytes());
                        trace.push(r.progress.unwrap_or(255));
                        for s in [r.id, r.app, r.title, r.msg] {
                            field(trace, s.unwrap_or_default().as_bytes());
                        }
                    }
                    Message::Reply(_) => {}
                },
                _ => {}
            }
        }
    }

    fn selection_points(out: &mut Vec<u8>, selection: Selection) {
        for point in [selection.start, selection.end] {
            out.extend_from_slice(&(point.column as u32).to_le_bytes());
            out.extend_from_slice(&(point.row as u32).to_le_bytes());
        }
    }

    fn input(&mut self, data: &[u8], out: &mut Vec<u8>) {
        match data[0] {
            b'U' => {
                let usage = self.0.image_usage().unwrap();
                for n in [
                    usage.limit,
                    usage.decoded_bytes,
                    usage.pending_bytes,
                    usage.images,
                    usage.frames,
                    usage.placements,
                ] {
                    out.extend_from_slice(&(n as u64).to_le_bytes());
                }
            }
            b'D' => {
                if let Some(bitmap) = ratty_vt::graphics::Bitmap::from_sixel(&data[1..], 16 << 20) {
                    out.extend_from_slice(&bitmap.width().to_le_bytes());
                    out.extend_from_slice(&bitmap.height().to_le_bytes());
                    out.extend_from_slice(bitmap.pixels());
                }
            }
            b'R' | b'J' => {
                let w = u16::from_le_bytes(data[1..3].try_into().unwrap()) as u32;
                let h = u16::from_le_bytes(data[3..5].try_into().unwrap()) as u32;
                let min = i32::from_le_bytes(data[5..9].try_into().unwrap());
                let max = i32::from_le_bytes(data[9..13].try_into().unwrap());
                assert!(w as u64 * h as u64 <= 4 << 20);
                let start = std::time::Instant::now();
                let full = &mut self.4;
                let (count, area, pixels) = if data[0] == b'J' {
                    if self.3.as_ref().map(ImageSurface::dimensions) != Some((w, h)) {
                        self.3 = Some(ImageSurface::new(w, h).unwrap());
                    }
                    let surface = self.3.as_mut().unwrap();
                    let dirty = surface.repaint(&self.0, min..=max);
                    (
                        dirty.len() as u32,
                        dirty.iter().map(|r| r.width * r.height).sum::<u32>(),
                        surface.pixels(),
                    )
                } else {
                    full.clear();
                    full.resize((w * h * 4) as usize, 0);
                    assert!(self.0.paint_images(w, h, full, min..=max));
                    (1, w * h, full.as_slice())
                };
                out.extend_from_slice(&(start.elapsed().as_nanos() as u64).to_le_bytes());
                out.extend_from_slice(&count.to_le_bytes());
                out.extend_from_slice(&area.to_le_bytes());
                out.extend_from_slice(pixels);
            }
            b'G' => {
                let id = u32::from_le_bytes(data[1..5].try_into().unwrap());
                if id == 0 {
                    self.0.set_image_limit(10_000_000);
                    return;
                }
                let Some(bitmap) = self.0.image(id) else {
                    return;
                };
                out.extend_from_slice(&bitmap.width().to_le_bytes());
                out.extend_from_slice(&bitmap.height().to_le_bytes());
                out.extend_from_slice(bitmap.pixels());
                for d in self.0.placements().iter().filter(|d| d.image == id) {
                    for value in [
                        d.placement,
                        d.z as u32,
                        d.columns,
                        d.rows,
                        d.visible as u32,
                        if d.visible { d.col as u32 } else { 0 },
                        if d.visible { d.row as u32 } else { 0 },
                        d.width,
                        d.height,
                        d.source_x,
                        d.source_y,
                        d.source_width,
                        d.source_height,
                        d.offset_x,
                        d.offset_y,
                    ] {
                        out.extend_from_slice(&value.to_le_bytes());
                    }
                }
            }
            b'V' => {
                let image = self.0.snapshot().unwrap();
                self.0 = if data == b"V\x01" {
                    Terminal::restore_with_ghostty_wrap(&image, image.len()).unwrap()
                } else {
                    let restored = Terminal::restore(&image).unwrap();
                    assert_eq!(image, restored.snapshot().unwrap());
                    restored
                };
                self.5.clear();
                self.dump(out);
            }
            b'H' => {
                let needle = std::str::from_utf8(&data[1..]).unwrap();
                let mut search = self.0.start_search(needle, usize::MAX);
                let mut hits = Vec::new();
                while !search.finished() {
                    hits.extend(search.advance(1));
                }
                let count = hits.len();
                if count == 0 {
                    return;
                }
                for reverse in [false, true] {
                    for i in 0..=count {
                        let index = if reverse { count - 1 - i % count } else { i % count };
                        let hit = hits[count - 1 - index];
                        out.extend_from_slice(&(index as u32).to_le_bytes());
                        Self::selection_points(out, hit);
                    }
                }
            }
            b'S' => {
                let needle = std::str::from_utf8(&data[1..]).unwrap();
                let count = self.0.search(needle, usize::MAX).len();
                out.extend_from_slice(count.to_string().as_bytes());
            }
            b'a' => {
                if data.len() == 5 {
                    let point = |i: usize| TextPoint {
                        column: data[i] as u16,
                        row: data[i + 1] as usize,
                    };
                    assert!(self.0.set_selection(Some(Selection {
                        start: point(1),
                        end: point(3),
                        rectangular: false,
                    })));
                }
                if let Some(selection) = self.0.selection() {
                    Self::selection_points(out, selection);
                }
            }
            b'w' => {
                let point = |i: usize| TextPoint {
                    column: data[i] as u16,
                    row: data[i + 1] as usize,
                };
                let range = if data.len() == 3 {
                    self.0.select_word(point(1))
                } else {
                    self.0.select_word_between(point(1), point(3))
                };
                if let Some(selection) = range {
                    Self::selection_points(out, selection);
                }
            }
            b'A' => {
                let range = if data.len() == 1 {
                    self.0.select_all()
                } else {
                    self.0.select_line(TextPoint {
                        column: data[1] as u16,
                        row: data[2] as usize,
                    })
                };
                if let Some(selection) = range {
                    Self::selection_points(out, selection);
                }
            }
            b'T' | b'O' => {
                let point = |i: usize| TextPoint {
                    column: data[i] as u16,
                    row: self.0.history().len() + data[i + 1] as usize,
                };
                let sel = Selection {
                    start: point(1),
                    end: point(3),
                    rectangular: data[5] != 0,
                };
                if data[0] == b'T' {
                    out.extend_from_slice(self.0.extract(sel).unwrap().as_bytes());
                } else {
                    out.push(sel.order() as u8);
                    out.push(sel.contains(point(6)) as u8);
                    let bounds = sel.ordered(data[8] != 0);
                    out.push((bounds == sel) as u8);
                    for p in [bounds.start, bounds.end] {
                        out.push(p.column as u8);
                        out.push((p.row - self.0.history().len()) as u8);
                    }
                }
            }
            b'L' => {
                let rows = self.0.viewport();
                let y = data[2] as usize;
                let cell = &rows[y].cells[data[1] as usize];
                let a = &cell.annotation;
                out.push(a.semantic as u8);
                out.push(self.0.cursor_at_prompt() as u8);
                out.push((cell.style == Style::plain()) as u8);
                out.push(rows[y].wrapped as u8);
                out.push((y > 0 && rows[y - 1].wrapped) as u8);
                if let Some(link) = &a.link {
                    out.extend_from_slice(link.uri.as_bytes());
                }
            }
            b'P' => out.extend(self.0.encode_paste(&data[1..])),
            b'f' => out.extend_from_slice(self.0.encode_color_scheme(data[1] != 0)),
            b'X' => {
                let start = u32::from_le_bytes(data[1..].try_into().unwrap());
                assert!(start <= 0x10f000 && start % 4096 == 0);
                for cp in start..start + 4096 {
                    if let Some(ch) = char::from_u32(cp) {
                        out.push(ratty_vt::codepoint_width(ch));
                    }
                }
            }
            b'y' => {
                let ms = u32::from_le_bytes(data[1..].try_into().unwrap());
                if let Some(delay) = self.0.tick_images_with_delay(ms).1 {
                    out.extend_from_slice(&delay.to_le_bytes());
                }
            }
            b't' => {
                let ms = u32::from_le_bytes(data[1..5].try_into().unwrap());
                out.push(self.0.tick_images(ms) as u8);
            }
            b'F' => out.extend_from_slice(self.0.encode_focus(data[1] != 0)),
            b'K' => {
                let cp = u32::from_le_bytes(data[6..10].try_into().unwrap());
                out.extend(self.0.encode_key(KeyEvent {
                    key: Key(data[1]),
                    action: [KeyAction::Release, KeyAction::Press, KeyAction::Repeat]
                        [data[2] as usize],
                    mods: data[3],
                    consumed: data[4],
                    composing: data[5] != 0,
                    unshifted: if cp == 0 { None } else { char::from_u32(cp) },
                    text: std::str::from_utf8(&data[10..]).unwrap(),
                }));
            }
            b'm' => self.1.reset(),
            b'M' => {
                out.extend(self.1.encode(
                    &self.0,
                    MouseEvent {
                        action: [
                            MouseAction::Press,
                            MouseAction::Release,
                            MouseAction::Motion,
                        ][data[1] as usize],
                        button: (data[2] != 0).then_some(data[2]),
                        mods: data[3],
                        any_button_pressed: data[4] != 0,
                        x: i32::from_le_bytes(data[5..9].try_into().unwrap()),
                        y: i32::from_le_bytes(data[9..13].try_into().unwrap()),
                    },
                ));
            }
            _ => panic!("Invalid host event"),
        }
    }

    fn dump(&mut self, out: &mut Vec<u8>) {
        // Reserve the fixed headers once, plus one byte per cell for typical text.
        let (cols, rows) = self.0.dimensions();
        out.reserve(11 + (rows as usize + self.0.history().len()) * (1 + 21 * cols as usize));
        let c = self.0.cursor();
        out.extend_from_slice(&c.x.to_le_bytes());
        out.extend_from_slice(&c.y.to_le_bytes());
        out.extend_from_slice(&[
            c.visible as u8,
            c.pending as u8,
            self.0.is_alternate() as u8,
        ]);
        out.extend_from_slice(&(self.0.history().len() as u32).to_le_bytes());
        // This renderer owns row damage. Rebuild changed rows on extraction,
        // including after a resize, and always read current wrap flags.
        let cached = (rows as usize).min(8192 / cols as usize).min(128);
        self.5.resize_with(cached, Vec::new);
        let cache = &mut self.5;
        self.0.visit_dirty_rows(|y| {
            if let Some(payload) = cache.get_mut(y as usize) {
                payload.clear();
            }
        });
        let mut previous = None;
        let mut empty = None;
        for (index, row) in self.0.viewport().iter().chain(self.0.history().iter()).enumerate() {
            if let Some(payload) = self.5.get_mut(index) {
                if !payload.is_empty() {
                    let start = out.len();
                    payload[0] = row.wrapped as u8;
                    out.extend_from_slice(payload);
                    previous = Some((&row.cells, start + 1, out.len()));
                    continue;
                }
            }
            out.push(row.wrapped as u8);
            let start = out.len();
            let repeated = previous.and_then(|(cells, from, to)| {
                row.cells.matches_compact(cells).then_some(from..to)
            }).or_else(|| {
                if row.cells.is_plain_blank() {
                    empty.replace(start).map(|from| from..from + cols as usize * 20)
                } else {
                    None
                }
            });
            if let Some(range) = repeated {
                out.extend_from_within(range);
            } else {
                row.cells.visit_runs(|count, kind, text, s| {
                    let text = if kind == CellKind::Blank {
                        b"".as_slice()
                    } else {
                        text.as_bytes()
                    };
                    let mut header = [0u8; 20];
                    header[0] = match kind {
                        CellKind::Blank | CellKind::Single => 0,
                        CellKind::Wide => 1,
                        CellKind::Tail => 2,
                        CellKind::Padding => 3,
                    };
                    header[1..5].copy_from_slice(&color(s.fg).to_le_bytes());
                    header[5..9].copy_from_slice(&color(s.bg).to_le_bytes());
                    header[9..13].copy_from_slice(&color(s.underline_color).to_le_bytes());
                    header[13..15].copy_from_slice(&s.flags.to_le_bytes());
                    header[15] = s.underline;
                    header[16..].copy_from_slice(&(text.len() as u32).to_le_bytes());
                    let start = out.len();
                    out.extend_from_slice(&header);
                    out.extend_from_slice(text);
                    // Double the initialized span until the entire run is present.
                    let mut written = 1;
                    while written < count {
                        let extra = written.min(count - written);
                        out.extend_from_within(start..start + extra * (header.len() + text.len()));
                        written += extra;
                    }
                });
            }
            if let Some(slot) = self.5.get_mut(index) {
                // Avoid retaining unbounded grapheme payloads across frames.
                if out.len() - start <= 24 * cols as usize {
                    slot.extend_from_slice(&out[start - 1..]);
                }
            }
            previous = Some((&row.cells, start, out.len()));
        }
    }
}

fn main() {
    driver::run();
}
