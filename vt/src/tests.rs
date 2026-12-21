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
