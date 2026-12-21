//! Reference adapter for libghostty-vt through Duvy's release bindings.
#[path = "../../src/driver.rs"]
mod driver;
use driver::{COLS, ROWS, field};
use duvy_vt::{
    Event, RenderState, Terminal, TerminalOptions,
    render::{CellIterator, RowIterator},
    screen::{Cell, CellContentTag, CellWide, Screen},
    style::{Style, StyleColor, Underline},
    terminal::{Point, PointCoordinate, ProgramStatusKind as Kind, ProgramStatusState as State},
};

fn color(c: StyleColor) -> u32 {
    match c {
        StyleColor::None => 256,
        StyleColor::Palette(i) => i.0 as u32,
        StyleColor::Rgb(rgb) => u32::from_be_bytes([1, rgb.r, rgb.g, rgb.b]),
    }
}

struct Engine(Terminal, Option<(RenderState, RowIterator, CellIterator)>);

impl Engine {
    fn new(history: usize) -> Self {
        let mut t = Terminal::new(TerminalOptions {
            cols: COLS,
            rows: ROWS,
            max_scrollback: if history == 0 { 0 } else { usize::MAX },
        })
        .unwrap();
        t.set_scrollback_max_lines(Some(history)).unwrap();
        t.set_program_status(true).unwrap();
        Self(t, None)
    }

    fn resize(&mut self, dims: [u16; 4], trace: &mut Vec<u8>) {
        self.0
            .resize(dims[0], dims[1], dims[2] as u32, dims[3] as u32)
            .unwrap();
        self.events(trace);
    }

    fn feed(&mut self, bytes: &[u8], trace: &mut Vec<u8>) {
        self.0.vt_write(bytes);
        self.events(trace);
    }

    fn events(&mut self, trace: &mut Vec<u8>) {
        if !self.0.has_events() {
            return;
        }
        for event in self.0.events() {
            match event {
                Event::PtyWrite(data) => {
                    trace.push(b'P');
                    field(trace, &data);
                }
                Event::Bell => trace.push(b'B'),
                Event::ProgressReport { state, progress } => {
                    trace.push(b'G');
                    let value = match progress {
                        Some(n) => format!("{};{}", state as u32, n),
                        None => (state as u32).to_string(),
                    };
                    field(trace, value.as_bytes());
                }
                Event::RenderHold(on) => trace.push(if on { b'H' } else { b'R' }),
                Event::PwdChanged(path) => {
                    trace.push(b'D');
                    field(trace, path.as_bytes());
                }
                Event::TitleChanged(title) => {
                    trace.push(b'T');
                    field(trace, title.as_bytes());
                }
                Event::ProgramStatus(r) => {
                    if r.state == State::Clear {
                        trace.push(b'C');
                        field(trace, r.id.as_bytes());
                        continue;
                    }
                    trace.push(b'S');
                    let state = match r.state {
                        State::Idle => "idle",
                        State::Working => "working",
                        State::Done => "done",
                        State::Blocked => "blocked",
                        State::Error => "error",
                        State::Clear => unreachable!(),
                    };
                    let kind = match r.kind {
                        Some(Kind::Permission) => "permission",
                        Some(Kind::Question) => "question",
                        Some(Kind::Auth) => "auth",
                        None => "",
                    };
                    field(trace, state.as_bytes());
                    field(trace, kind.as_bytes());
                    trace.push(r.progress.unwrap_or(255));
                    for s in [r.id, r.app, r.title, r.message] {
                        field(trace, s.as_bytes());
                    }
                }
                _ => {}
            }
        }
    }

    fn dump(&mut self, out: &mut Vec<u8>) {
        let t = &self.0;
        out.extend_from_slice(&[
            t.cursor_x().unwrap() as u8,
            t.cursor_y().unwrap() as u8,
            t.is_cursor_visible().unwrap() as u8,
            t.is_cursor_pending_wrap().unwrap() as u8,
            (t.active_screen().unwrap() == Screen::Alternate) as u8,
        ]);
        out.extend_from_slice(&(t.scrollback_rows().unwrap() as u32).to_le_bytes());
        let (render, rows, cells) = self.1.get_or_insert_with(|| {
            (
                RenderState::new().unwrap(),
                RowIterator::new().unwrap(),
                CellIterator::new().unwrap(),
            )
        });
        let frame = render.update(t).unwrap();
        let mut it = rows.update(&frame).unwrap();
        while let Some(row) = it.next() {
            out.push(row.raw_row().unwrap().is_wrapped().unwrap() as u8);
            let mut col = cells.update(row).unwrap();
            while let Some(cell) = col.next() {
                let raw = cell.raw_cell().unwrap();
                let s = if raw.has_styling().unwrap() {
                    cell.style().unwrap()
                } else {
                    Style::default()
                };
                let mut text = String::new();
                if raw.has_text().unwrap() {
                    cell.graphemes_utf8(&mut text).unwrap();
                }
                encode_cell(out, raw, s, &text);
            }
        }
        // History is outside RenderState. Read it after timing through grid references.
        for y in 0..t.scrollback_rows().unwrap() as u32 {
            for x in 0..t.cols().unwrap() {
                let pos = t
                    .grid_ref(Point::History(PointCoordinate { x, y }))
                    .unwrap();
                if x == 0 {
                    out.push(pos.row().unwrap().is_wrapped().unwrap() as u8);
                }
                let raw = pos.cell().unwrap();
                let style = if raw.has_styling().unwrap() {
                    pos.style().unwrap()
                } else {
                    Style::default()
                };
                let mut chars = [' '; 128];
                let n = pos.graphemes(&mut chars).unwrap();
                let text: String = chars[..n].iter().collect();
                encode_cell(out, raw, style, &text);
            }
        }
    }
}

fn encode_cell(out: &mut Vec<u8>, raw: Cell, s: Style, text: &str) {
    let width = match raw.wide().unwrap() {
        CellWide::Narrow => 0,
        CellWide::Wide => 1,
        CellWide::SpacerTail => 2,
        CellWide::SpacerHead => 3,
    };
    out.push(width);
    let bg = match raw.content_tag().unwrap() {
        CellContentTag::BgColorPalette => StyleColor::Palette(raw.bg_color_palette().unwrap()),
        CellContentTag::BgColorRgb => StyleColor::Rgb(raw.bg_color_rgb().unwrap()),
        _ => s.bg_color,
    };
    for ink in [s.fg_color, bg, s.underline_color] {
        out.extend_from_slice(&color(ink).to_le_bytes());
    }
    let flags = [
        s.bold,
        s.faint,
        s.italic,
        s.underline != Underline::None,
        s.blink,
        s.inverse,
        s.invisible,
        s.strikethrough,
        s.overline,
    ]
    .into_iter()
    .enumerate()
    .fold(0u16, |bits, (i, on)| bits | ((on as u16) << i));
    out.extend_from_slice(&flags.to_le_bytes());
    out.push(s.underline as u8);
    let glyph = if width >= 2 { "" } else { text };
    field(out, glyph.as_bytes());
}

fn main() {
    assert_eq!(duvy_vt::ffi::VERSION, "1.0.0");
    driver::run();
}
