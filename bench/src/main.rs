//! Ratty adapter for the shared, headless measurement protocol.
mod driver;
use driver::{COLS, ROWS, field};
use osc7501::{Capabilities, Message};
use ratty_vt::{CellKind, Color, Event, Terminal};

fn color(c: Color) -> u32 {
    match c {
        Color::Default => 256,
        Color::Indexed(i) => i as u32,
        Color::Rgb(r, g, b) => u32::from_be_bytes([1, r, g, b]),
    }
}

struct Engine(Terminal);

impl Engine {
    fn new(history: usize) -> Self {
        // Measured standard-page capacity for this width in libghostty-vt 1.0.0.
        // Boundary tests check the actual rows before and after each eviction.
        const PAGE_ROWS_96: usize = 478;
        assert_eq!(COLS, 96);
        Self(Terminal::with_history_pages(COLS, ROWS, history, PAGE_ROWS_96).unwrap())
    }

    fn resize(&mut self, dims: [u16; 4], trace: &mut Vec<u8>) {
        assert!(
            self.0
                .resize_with_pixels(dims[0], dims[1], dims[2] as u32, dims[3] as u32)
        );
        self.events(trace);
    }

    fn feed(&mut self, mut bytes: &[u8], trace: &mut Vec<u8>) {
        while !bytes.is_empty() {
            let n = self.0.feed(bytes);
            bytes = &bytes[n..];
            self.events(trace);
        }
    }

    fn events(&mut self, trace: &mut Vec<u8>) {
        for event in self.0.take_events() {
            match event {
                Event::PtyWrite(data) => {
                    trace.push(b'P');
                    field(trace, &data);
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

    fn dump(&self, out: &mut Vec<u8>) {
        let c = self.0.cursor();
        out.extend_from_slice(&[
            c.x as u8,
            c.y as u8,
            c.visible as u8,
            c.pending as u8,
            self.0.is_alternate() as u8,
        ]);
        out.extend_from_slice(&(self.0.history().len() as u32).to_le_bytes());
        for row in self.0.viewport().iter().chain(self.0.history().iter()) {
            out.push(row.wrapped as u8);
            row.cells.visit(|kind, text, s| {
                out.push(match kind {
                    CellKind::Blank | CellKind::Single => 0,
                    CellKind::Wide => 1,
                    CellKind::Tail => 2,
                    CellKind::Padding => 3,
                });
                for ink in [s.fg, s.bg, s.underline_color] {
                    out.extend_from_slice(&color(ink).to_le_bytes());
                }
                out.extend_from_slice(&s.flags.to_le_bytes());
                out.push(s.underline);
                field(
                    out,
                    if kind == CellKind::Blank {
                        b""
                    } else {
                        text.as_bytes()
                    },
                );
            });
        }
    }
}

fn main() {
    driver::run();
}
