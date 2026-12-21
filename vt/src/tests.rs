use super::*;

#[test]
fn dimensions_and_damage() {
    assert!(Terminal::new(0, 1, 0).is_none());
    assert!(Terminal::new(1, 0, 0).is_none());
    assert!(Terminal::new(65535, 65535, 0).is_none());
    assert!(Terminal::new(1, 1, usize::MAX).is_none());
    let mut t = Terminal::new(10, 2, 0).unwrap();
    assert_eq!(t.take_dirty_rows(), vec![0, 1]);
    assert!(t.take_dirty_rows().is_empty());
    assert_eq!(t.feed(b"x\ty\x08z\rA"), 7);
    assert_eq!(t.plain_text(), "A       z\n");
    assert_eq!(t.take_dirty_rows(), vec![0]);
    t.feed(b"\nB\r\n");
    assert_eq!(t.plain_text(), " B\n");
    assert!(t.history().is_empty());
    assert_eq!(t.take_dirty_rows(), vec![0, 1]);
}

#[test]
fn delayed_wrap_and_eviction() {
    let mut t = Terminal::new(1, 1, 1).unwrap();
    t.feed(b"A");
    assert!(t.cursor().pending && t.history().is_empty());
    t.feed(b"BC");
    assert_eq!(t.history().len(), 1);
    assert!(t.history()[0].wrapped);
    assert_eq!(t.history()[0].cells[0].text, "B");
    assert_eq!(t.viewport()[0].cells[0].text, "C");
    t.feed(b"\rD\n");
    assert!(!t.history()[0].wrapped);
    assert!(!t.cursor().pending);
}

#[test]
fn cursor_edits_and_exact_replies() {
    let mut t = Terminal::new(4, 2, 0).unwrap();
    t.feed(b"abcd\x1b[A!\x1b[6n\x1b[K?\x1b[31mY");
    assert_eq!(t.plain_text(), "abc?\nY");
    t.feed(b"\x1b7\x1b[999999;999H\x1b[6n\x1b[5n\x1b8\x1b[?25l");
    assert_eq!(t.take_events(), vec![
        Event::PtyWrite(b"\x1b[1;4R".to_vec()),
        Event::PtyWrite(b"\x1b[2;4R".to_vec()),
        Event::PtyWrite(b"\x1b[0n".to_vec()),
    ]);
    assert!(!t.cursor().visible);
    t.feed(b"\x1b[?25h\x1b[1J");
    assert_eq!(t.plain_text(), "\n");
    assert!(t.cursor().visible);
}

#[test]
fn every_split_preserves_state_and_events() {
    let data = "å\x1b[2;3HX\x1b]2;ok\x1b\\\x07\x1bPabc\x1b\\\x1b[6n\x1bcY\x1b[3".as_bytes();
    let mut t = Terminal::new(4, 2, 1).unwrap();
    t.feed(data);
    for i in 0..=data.len() {
        let mut split = Terminal::new(4, 2, 1).unwrap();
        split.feed(&data[..i]);
        split.feed(&data[i..]);
        assert_eq!(split, t);
    }
    assert_eq!(t.plain_text(), "Y\n");
    assert_eq!(t.take_events(), vec![Event::Title("ok".to_string()), Event::Bell,
        Event::PtyWrite(b"\x1b[2;4R".to_vec()), Event::Reset]);
}

#[test]
fn discard_and_recover() {
    let mut t = Terminal::new(10, 1, 0).unwrap();
    t.feed(b"\x1b]2;");
    t.feed(&vec![b'x'; 5000]);
    t.feed(b"\x07\x1b[");
    t.feed(&vec![b'9'; 300]);
    t.feed(b"GX\x1b_\x1b]2;hidden\x07\x1b\\\x1b]2;bad\x18Y\xf0\x1b[6n\xff");
    assert_eq!(t.plain_text(), "XY��");
    assert_eq!(t.take_events(), vec![Event::PtyWrite(b"\x1b[1;4R".to_vec())]);
    assert_eq!(t.feed(&[7; 257]), 256);
    assert_eq!(t.take_events().len(), 256);
    assert_eq!(t.feed(&[7]), 1);
}

#[test]
fn styles_and_background_erase() {
    let mut t = Terminal::new(8, 1, 0).unwrap();
    t.feed(b"\x1b[1;2;3;4;5;7;8;9;38;5;164;48;2;255;0;12mA\x1b[K");
    let row = &t.viewport()[0].cells;
    assert_eq!(row[0].style, Style { fg: Color::Indexed(164), bg: Color::Rgb(255, 0, 12), flags: 255 });
    assert_eq!(row[1], Cell::blank(Color::Rgb(255, 0, 12)));
    t.feed(b"\x1b[22;23;24;25;27;28;29;39;49mB\x1b[31;44mC\x1b[92;107mD\x1b[mE");
    let row = &t.viewport()[0].cells;
    assert_eq!(row[1].style, Style::plain());
    assert_eq!(row[2].style, Style { fg: Color::Indexed(1), bg: Color::Indexed(4), flags: 0 });
    assert_eq!(row[3].style, Style { fg: Color::Indexed(10), bg: Color::Indexed(15), flags: 0 });
    assert_eq!(row[4].style, Style::plain());
}

#[test]
fn invalid_extended_colors_do_not_leak_attributes() {
    let mut t = Terminal::new(2, 1, 0).unwrap();
    t.feed(b"\x1b[38;5;256;48;2;1;2;999;38;2;1mA\x1b[38;2;1;2;3;48;5;8;999mB");
    assert_eq!(t.viewport()[0].cells[0].style, Style::plain());
    assert_eq!(t.viewport()[0].cells[1].style, Style {
        fg: Color::Rgb(1, 2, 3), bg: Color::Indexed(8), flags: 0,
    });
}
