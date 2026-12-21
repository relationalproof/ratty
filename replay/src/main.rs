//! Read a VT stream from stdin. Keep the input buffer bounded, even for long recordings.
use osc7501::{Capabilities, State};
use ratty_vt::{Color, Event, Message, Terminal};
use std::io::{self, Read, Write};

fn color(c: Color) -> u32 {
    match c {
        Color::Default => 256,
        Color::Indexed(i) => i as u32,
        Color::Rgb(r, g, b) => u32::from_be_bytes([1, r, g, b]),
    }
}

// The probe includes the style flags but omits underline kind and color. Its adapter handles the reference's
// coarser projection of text attributes and hidden cursors.
fn dump(t: &Terminal, status: u8, replies: u64) -> Vec<u8> {
    let c = t.cursor();
    let mut bytes = format!(
        "{} {} {} {} {} {} {}\n",
        c.x,
        c.y,
        c.visible as u8,
        c.pending as u8,
        t.history().len(),
        status,
        replies
    )
    .into_bytes();
    for row in t.viewport() {
        for cell in &row.cells {
            bytes.extend_from_slice(&color(cell.style.fg).to_le_bytes());
            bytes.extend_from_slice(&color(cell.style.bg).to_le_bytes());
            bytes.extend_from_slice(&cell.style.flags.to_le_bytes());
            bytes.extend_from_slice(&(cell.text.len() as u32).to_le_bytes());
            bytes.extend_from_slice(cell.text.as_bytes());
        }
    }
    bytes
}

fn main() -> std::process::ExitCode {
    std::process::ExitCode::from(run())
}

fn run() -> u8 {
    let mut args = std::env::args().skip(1);
    let mut probe = false;
    let mut dims = [80usize, 24, 16384, 1000];
    let mut i = 0;
    for arg in args.by_ref() {
        if arg == "--dump" {
            probe = true;
            continue;
        }
        let Ok(n) = arg.parse::<usize>() else {
            return 2;
        };
        if i == dims.len() {
            return 2;
        }
        dims[i] = n;
        i += 1;
    }
    if dims[0] > 65535 || dims[1] > 65535 || !(1..=65536).contains(&dims[2]) {
        return 2;
    }
    let Some(mut term) = Terminal::new(dims[0] as u16, dims[1] as u16, dims[3]) else {
        return 2;
    };
    // Replay exercises the complete OSC 7501 protocol fixture suite.
    term.set_padded_queries(true);
    let mut buf = vec![0; dims[2]];
    let mut status = 0;
    let mut replies = 0u64;
    let mut input = io::stdin();
    loop {
        let Ok(n) = input.read(&mut buf) else {
            return 1;
        };
        if n == 0 {
            break;
        }
        let mut pos = 0;
        while pos < n {
            pos += term.feed(&buf[pos..n]);
            for event in term.take_events() {
                match event {
                    Event::Reset | Event::ProgramStatus(Message::Clear(_), _) => status = 0,
                    Event::ProgramStatus(Message::Report(report), _) => {
                        status = match report.state {
                            State::Idle => 0,
                            State::Working => 1,
                            State::Blocked => 2,
                            State::Done => 3,
                            State::Error => 4,
                        };
                    }
                    Event::ProgramStatus(Message::Query, end) => {
                        if let Ok(bytes) =
                            osc7501::encode(&Message::Reply(Capabilities::default()), end)
                        {
                            replies = replies.saturating_add(bytes.len() as u64);
                        }
                    }
                    Event::PtyWrite(bytes) => replies = replies.saturating_add(bytes.len() as u64),
                    _ => {}
                }
            }
        }
    }
    let output = if probe {
        dump(&term, status, replies)
    } else {
        format!("{}\n", term.plain_text()).into_bytes()
    };
    let mut out = io::stdout();
    if out.write_all(&output).is_err() || out.flush().is_err() {
        return 1;
    }
    0
}
