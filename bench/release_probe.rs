//! Compile this driver separately against both portable release libraries.
use ratty_vt::Terminal;
use std::hint::black_box;
use std::io::{self, Write};
use std::time::Instant;

fn main() {
    let case = std::env::args().nth(1).unwrap();
    let history = match case.as_str() {
        "primary" | "alternate" | "redraw" | "short" => 0,
        "scrollback" | "hidden-primary" => 1000,
        _ => panic!("Unknown workload"),
    };
    let mut t = Terminal::with_ghostty_history(96, 26, history).unwrap();
    for i in 0..600 {
        t.feed(format!("Row {i:03} 界\r\n").as_bytes());
    }
    if matches!(case.as_str(), "alternate" | "hidden-primary") {
        t.feed(b"\x1b[?1049h\x1b[Hheader");
    }
    let mut samples = Vec::with_capacity(31);
    for batch in 0..34 {
        let start = Instant::now();
        for _ in 0..128 {
            match case.as_str() {
                "redraw" => {
                    t.feed(b"\x1b[H\x1b[32mStatus\x1b[0m\x1b[K\x1b[2;1HReady\x1b[K");
                }
                "short" => {
                    t.feed(b"example\r\n");
                }
                _ => {
                    for rows in [16, 40, 26] {
                        assert!(t.resize(96, rows));
                    }
                }
            }
            black_box(&t);
        }
        if batch >= 3 {
            samples.push(start.elapsed().as_nanos().to_string());
        }
    }
    println!("{}", samples.join(" "));
    io::stdout().write_all(&t.snapshot().unwrap()).unwrap();
}
