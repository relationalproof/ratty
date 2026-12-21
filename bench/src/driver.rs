//! Both engines use this driver. Only feeding preloaded chunks and
//! collecting their events belongs inside the timed interval.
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

pub fn run() {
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
    let last = engines.last().unwrap();
    let mut output = Vec::new();
    field(&mut output, &trace);
    last.dump(&mut output);
    println!("{}", elapsed);
    io::stdout().write_all(&output).unwrap();
}
