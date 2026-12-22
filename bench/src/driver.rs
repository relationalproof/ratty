//! The batch mode measures ingestion. The interactive mode measures
//! ingestion and viewport extraction in separate intervals.
use crate::Engine;
use std::io::{self, Read, Write};
use std::time::Instant;

pub const COLS: u16 = 96;
pub const ROWS: u16 = 26;

pub fn field(out: &mut Vec<u8>, data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
}

fn barrier() {
    println!("ready");
    io::stdout().flush().unwrap();
    io::stdin().read_exact(&mut [0; 1]).unwrap();
}

// Read length-prefixed PTY writes until a zero-length message. Both engines
// retain terminal state, trace capacity, and frame buffers across writes.
fn interactive() {
    let history = std::env::args()
        .nth(2)
        .map_or(0, |v| v.parse::<usize>().unwrap());
    // Large history checks sample once per operation, even with byte writes.
    let mut chunk = std::env::args()
        .nth(3)
        .map_or(65536, |v| v.parse::<usize>().unwrap());
    assert!(history <= 1000 && (1..=65536).contains(&chunk));
    let mut engine = Engine::new(history);
    let mut input = Vec::new();
    let mut trace = Vec::new();
    let mut frame = Vec::new();
    let mut reader = io::stdin();
    let mut writer = io::stdout();
    loop {
        let mut len = [0; 4];
        reader.read_exact(&mut len).unwrap();
        let n = u32::from_le_bytes(len) as usize;
        if n == 0 {
            break;
        }
        // Construct a fresh engine for the next differential case. Keep
        // the process and scratch buffers alive across the entire shard.
        if n == u32::MAX as usize - 1 {
            reader.read_exact(&mut len).unwrap();
            let history = u32::from_le_bytes(len) as usize;
            reader.read_exact(&mut len).unwrap();
            chunk = u32::from_le_bytes(len) as usize;
            assert!(history <= 1000 && (1..=65536).contains(&chunk));
            engine = Engine::new(history);
            continue;
        }
        // Bit 31 marks a host event. The payload in the response is the
        // resulting PTY byte sequence, with both timing fields set to zero.
        if (0x80000001..=0x80001000).contains(&n) {
            input.resize(n & 0xffff, 0);
            reader.read_exact(&mut input).unwrap();
            frame.clear();
            engine.input(&input, &mut frame);
            writer.write_all(&[0; 16]).unwrap();
            field_to_writer(&mut writer, &frame);
            continue;
        }
        let resize = n == u32::MAX as usize;
        assert!(resize || n <= 65536);
        input.resize(if resize { 8 } else { n }, 0);
        reader.read_exact(&mut input).unwrap();
        trace.clear();
        frame.clear();
        let start = Instant::now();
        if resize {
            let mut dims = [0u16; 4];
            for (target, pair) in dims.iter_mut().zip(input.chunks_exact(2)) {
                *target = u16::from_le_bytes([pair[0], pair[1]]);
            }
            engine.resize(dims, &mut trace);
        } else {
            for part in input.chunks(chunk) {
                engine.feed(part, &mut trace);
            }
        }
        let feed = start.elapsed().as_nanos() as u64;
        let start = Instant::now();
        field(&mut frame, &trace);
        engine.dump(&mut frame);
        let extract = start.elapsed().as_nanos() as u64;
        writer.write_all(&feed.to_le_bytes()).unwrap();
        writer.write_all(&extract.to_le_bytes()).unwrap();
        field_to_writer(&mut writer, &frame);
    }
}

fn field_to_writer(writer: &mut impl Write, frame: &[u8]) {
    writer
        .write_all(&(frame.len() as u32).to_le_bytes())
        .unwrap();
    writer.write_all(frame).unwrap();
    writer.flush().unwrap();
}

pub fn run() {
    if std::env::args().nth(1).as_deref() == Some("--frames") {
        return interactive();
    }
    let mut args = std::env::args()
        .skip(1)
        .map(|s| s.parse::<usize>().unwrap());
    let chunk = args.next().unwrap();
    let panes = args.next().unwrap();
    let size = args.next().unwrap();
    let history = args.next().unwrap();
    assert!(chunk > 0 && (1..=64).contains(&panes) && size <= 16 << 20 && history <= 1000);

    let mut input = vec![0; size];
    io::stdin().read_exact(&mut input).unwrap();
    if panes > 1 {
        barrier();
    }
    let mut engines = Vec::new();
    for _ in 0..panes {
        engines.push(Engine::new(history));
    }
    let mut trace = Vec::new();
    let start = Instant::now();
    for engine in &mut engines {
        for block in input.chunks(chunk) {
            engine.feed(block, &mut trace);
        }
    }
    let elapsed = start.elapsed().as_nanos();
    if panes > 1 {
        barrier();
    }
    let last = engines.last_mut().unwrap();
    let mut output = Vec::new();
    field(&mut output, &trace);
    last.dump(&mut output);
    println!("{}", elapsed);
    io::stdout().write_all(&output).unwrap();
}
