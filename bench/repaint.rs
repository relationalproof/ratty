//! Time batches of cache hits separately from the per-frame probe and the clock.
use ratty_vt::{Terminal, graphics::ImageSurface};
use std::hint::black_box;
use std::io::{self, Write};
use std::time::Instant;

fn main() {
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
        "all" => ((i32::MIN, i32::MAX), [0, 255, 0, 255]),
        "lower" => ((-1, 0), [255, 0, 0, 255]),
        _ => panic!("Unknown layer selection"),
    };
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
        for _ in 0..calls {
            let (lo, hi) = black_box(bounds);
            damage |= black_box(&mut surface).repaint(black_box(&terminal), lo..=hi).len();
        }
        let ns = start.elapsed().as_nanos();
        assert_eq!(damage, 0);
        assert_eq!(surface.pixels(), expected);
        if batch != 0 {
            times.push(ns.to_string());
        }
    }
    println!("{}", times.join(" "));
    io::stdout().write_all(surface.pixels()).unwrap();
}
