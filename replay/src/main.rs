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

// The CLI dump omits underline kind and color. The strict probe exports both.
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

fn drain(term: &mut Terminal, status: &mut u8, replies: &mut u64) {
    for event in term.take_events() {
        match event {
            Event::Reset | Event::ProgramStatus(Message::Clear(_), _) => *status = 0,
            Event::ProgramStatus(Message::Report(report), _) => {
                *status = match report.state {
                    State::Idle => 0,
                    State::Working => 1,
                    State::Blocked => 2,
                    State::Done => 3,
                    State::Error => 4,
                };
            }
            Event::ProgramStatus(Message::Query, end) => {
                if let Ok(bytes) = osc7501::encode(&Message::Reply(Capabilities::default()), end) {
                    *replies = (*replies).saturating_add(bytes.len() as u64);
                }
            }
            Event::PtyWrite(bytes) => *replies = (*replies).saturating_add(bytes.len() as u64),
            _ => {}
        }
    }
}

fn main() -> std::process::ExitCode {
    std::process::ExitCode::from(run())
}

fn run() -> u8 {
    let mut args = std::env::args().skip(1);
    let mut probe = false;
    let mut save = false;
    let mut resume = false;
    let mut image_limit = None;
    let mut resize = None;
    let mut dims = [80usize, 24, 16384, 1000];
    let mut i = 0;
    while let Some(arg) = args.next() {
        if arg == "--resize" {
            let Some(cols) = args.next().and_then(|v| v.parse::<u16>().ok()) else {
                return 2;
            };
            let Some(rows) = args.next().and_then(|v| v.parse::<u16>().ok()) else {
                return 2;
            };
            if resize.is_some() || cols == 0 || rows == 0 {
                return 2;
            }
            resize = Some((cols, rows));
            continue;
        }
        if arg == "--image-limit" {
            let Some(limit) = args.next().and_then(|v| v.parse::<usize>().ok()) else {
                return 2;
            };
            if image_limit.is_some() || limit > ratty_vt::graphics::MAX_BYTES {
                return 2;
            }
            image_limit = Some(limit);
            continue;
        }
        if arg == "--snapshot" {
            save = true;
            continue;
        }
        if arg == "--restore" {
            resume = true;
            continue;
        }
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
    if (probe && save)
        || (resize.is_some() && !resume)
        || (resume && (i != 0 || image_limit.is_some()))
    {
        return 2;
    }
    let mut buf = vec![0; dims[2]];
    let mut status = 0;
    let mut replies = 0u64;
    let mut input = io::stdin();
    let mut term = if resume {
        // The CLI keeps its own status and reply counters outside the VT image.
        let mut header = [0; 13];
        if input.read_exact(&mut header).is_err() {
            return 1;
        }
        let size = u32::from_le_bytes(header[..4].try_into().unwrap()) as usize;
        status = header[4];
        replies = u64::from_le_bytes(header[5..].try_into().unwrap());
        if status > 4 || size > 128 << 20 {
            return 2;
        }
        let mut image = vec![0; size];
        if input.read_exact(&mut image).is_err() {
            return 1;
        }
        let Ok(term) = Terminal::restore(&image) else {
            return 2;
        };
        term
    } else {
        let Some(mut term) = Terminal::new(dims[0] as u16, dims[1] as u16, dims[3]) else {
            return 2;
        };
        term.set_padded_queries(true);
        if let Some(limit) = image_limit {
            term.set_image_limit(limit);
        }
        term
    };
    if let Some((cols, rows)) = resize {
        if !term.resize(cols, rows) {
            return 2;
        }
        // A resize can emit a mode 2048 report even when stdin ends here.
        drain(&mut term, &mut status, &mut replies);
    }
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
            drain(&mut term, &mut status, &mut replies);
        }
    }
    let output = if save {
        let Ok(image) = term.snapshot() else {
            return 1;
        };
        let mut out = (image.len() as u32).to_le_bytes().to_vec();
        out.push(status);
        out.extend_from_slice(&replies.to_le_bytes());
        out.extend_from_slice(&image);
        out
    } else if probe {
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
