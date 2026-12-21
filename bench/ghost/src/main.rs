//! Reference adapter for libghostty-vt through Duvy's release bindings.
#[path = "../../src/driver.rs"]
mod driver;
use driver::{COLS, ROWS, field};
use duvy_vt::{
    Event, RenderState, Terminal, TerminalOptions,
    render::{CellIterator, RowIterator},
    screen::{CellContentTag, CellWide, Screen},
    style::{Style, StyleColor, Underline},
    terminal::{ProgramStatusKind as Kind, ProgramStatusState as State},
};

fn color(c: StyleColor) -> u32 {
    match c {
        StyleColor::None => 256,
        StyleColor::Palette(i) => i.0 as u32,
        StyleColor::Rgb(rgb) => u32::from_be_bytes([1, rgb.r, rgb.g, rgb.b]),
    }
}

struct Engine(Terminal);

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
        Self(t)
    }

    fn feed(&mut self, bytes: &[u8], trace: &mut Vec<u8>) {
        self.0.vt_write(bytes);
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

    fn dump(&self, out: &mut Vec<u8>) {
        let t = &self.0;
        out.extend_from_slice(&[
            t.cursor_x().unwrap() as u8,
            t.cursor_y().unwrap() as u8,
            t.is_cursor_visible().unwrap() as u8,
            t.is_cursor_pending_wrap().unwrap() as u8,
            (t.active_screen().unwrap() == Screen::Alternate) as u8,
        ]);
        out.extend_from_slice(&(t.scrollback_rows().unwrap() as u32).to_le_bytes());
        let mut render = RenderState::new().unwrap();
        let mut rows = RowIterator::new().unwrap();
        let mut cells = CellIterator::new().unwrap();
        let frame = render.update(t).unwrap();
        let mut it = rows.update(&frame).unwrap();
        while let Some(row) = it.next() {
            out.push(row.raw_row().unwrap().is_wrapped().unwrap() as u8);
            let mut col = cells.update(row).unwrap();
            while let Some(cell) = col.next() {
                let raw = cell.raw_cell().unwrap();
                let width = match raw.wide().unwrap() {
                    CellWide::Narrow => 0,
                    CellWide::Wide => 1,
                    CellWide::SpacerTail => 2,
                    CellWide::SpacerHead => 3,
                };
                out.push(width);
                let s = if raw.has_styling().unwrap() {
                    cell.style().unwrap()
                } else {
                    Style::default()
                };
                let bg = match raw.content_tag().unwrap() {
                    CellContentTag::BgColorPalette => {
                        StyleColor::Palette(raw.bg_color_palette().unwrap())
                    }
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
                let mut text = String::new();
                if width < 2 {
                    if raw.has_text().unwrap() {
                        cell.graphemes_utf8(&mut text).unwrap();
                    }
                    if text.is_empty() {
                        text.push(' ');
                    }
                }
                field(out, text.as_bytes());
            }
        }
    }
}

fn main() {
    assert_eq!(duvy_vt::ffi::VERSION, "1.0.0");
    driver::run();
}
