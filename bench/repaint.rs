//! Time batches of cache hits separately from the per-frame probe and the clock.
use ratty_vt::{Terminal, graphics::ImageSurface};
use std::hint::black_box;
use std::io::{self, Write};
use std::time::Instant;

fn main() {
    // Select the API outside the loop so ordinary repaints pay no dispatch cost.
    #[cfg(retained_layers)]
    if std::env::args().nth(1).unwrap().starts_with("last-") {
        run::<true>();
        return;
    }
    run::<false>();
}

fn run<const RETAINED: bool>() {
    let mut terminal = Terminal::new(8, 4, 0).unwrap();
    terminal.resize_with_pixels(8, 4, 2, 2);
    terminal.set_image_limit(128);
    for packet in [
        b"\x1b_Ga=T,i=1,p=1,C=1,s=1,v=1,z=-1;/wAA/w==\x1b\\".as_slice(),
        b"\x1b_Ga=T,i=2,p=2,C=1,s=1,v=1,z=1;AP8A/w==\x1b\\",
    ] {
        assert_eq!(terminal.feed(packet), packet.len());
    }
    let args: Vec<_> = std::env::args().collect();
    let (bounds, color) = match args[1].as_str() {
        "all" | "typing" | "last-all" => ((i32::MIN, i32::MAX), [0, 255, 0, 255]),
        "lower" | "last-lower" => ((-1, 0), [255, 0, 0, 255]),
        _ => panic!("Unknown layer selection"),
    };
    let typing = args[1] == "typing";
    terminal.feed(b"\x1b[2;1H");
    let calls: usize = args[2].parse().unwrap();
    let mut surface = ImageSurface::new(16, 8).unwrap();
    let mut expected = vec![0; 16 * 8 * 4];
    assert!(terminal.paint_images(16, 8, &mut expected, bounds.0..=bounds.1));
    assert_eq!(expected[..4], color);
    assert_eq!(surface.repaint(&terminal, bounds.0..=bounds.1).len(), 1);
    assert_eq!(surface.pixels(), expected);
    let mut times = Vec::new();
    for batch in 0..32 {
        let mut damage = 0;
        let start = Instant::now();
        for i in 0..calls {
            if typing {
                terminal.feed(b"\r");
                let key = if i % 2 == 0 { b'A' } else { b'B' };
                terminal.feed(&[27, b'[', b'?', b'2', b'5', b'l', key, 27, b'[', b'?', b'2', b'5', b'h']);
            }
            let surface = black_box(&mut surface);
            let terminal = black_box(&terminal);
            #[cfg(retained_layers)]
            if RETAINED {
                damage |= surface.repaint_last(terminal).len();
                continue;
            }
            let (lo, hi) = black_box(bounds);
            damage |= surface.repaint(terminal, lo..=hi).len();
        }
        let ns = start.elapsed().as_nanos();
        assert_eq!(damage, 0);
        assert_eq!(surface.pixels(), expected);
        if batch != 0 {
            times.push(ns.to_string());
        }
    }
    if typing {
        assert_eq!(terminal.viewport()[1].cells[0].text, "B");
    }
    println!("{}", times.join(" "));
    io::stdout().write_all(surface.pixels()).unwrap();
}
