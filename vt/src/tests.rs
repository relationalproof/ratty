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
fn damage_flags_follow_only_visible_rows_across_resizes() {
    let mut t = Terminal::new(8, 3, 16).unwrap();
    for rows in [64, 1, 63, 65, 66, 2, 64] {
        assert!(t.resize(8, rows));
        let bytes = t.snapshot().unwrap();
        let mut copy = Terminal::restore(&bytes).unwrap();
        assert_eq!(copy.snapshot().unwrap(), bytes);
        for term in [&mut t, &mut copy] {
            let expected: Vec<u16> = (0..rows).collect();
            assert_eq!(term.take_dirty_rows(), expected);
            assert!(term.take_dirty_rows().is_empty());
            term.feed(b"\x1b[HX");
            assert_eq!(term.take_dirty_rows(), vec![0]);
        }
        assert_eq!(t.snapshot().unwrap(), copy.snapshot().unwrap());
    }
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
fn count_appends_across_page_eviction_and_wrap() {
    let mut t = Terminal::with_history_pages(1, 1, 2, 2).unwrap();
    assert_eq!(t.feed_with_history(b"ABC"), (3, Some(2)));
    assert_eq!(t.history().len(), 2);
    assert_eq!(t.feed_with_history(b"D"), (1, Some(1)));
    assert_eq!(t.history().len(), 1);
    assert_eq!(t.feed_with_history(b"EFGH"), (4, Some(4)));
    assert_eq!(t.history()[0].cells[0].text, "G");
    assert_eq!(t.feed_with_history(b""), (0, Some(0)));
    let mut disabled = Terminal::new(1, 1, 0).unwrap();
    assert_eq!(disabled.feed_with_history(b"AB"), (2, Some(0)));
}

#[test]
fn history_count_is_local_to_the_consumed_prefix() {
    let mut t = Terminal::new(4, 1, 3).unwrap();
    t.feed(&[7; 255]);
    assert_eq!(t.feed_with_history(b"\n\x07\n"), (2, Some(1)));
    assert_eq!(t.feed_with_history(b"\n"), (0, Some(0)));
    assert_eq!(t.take_events().len(), 256);
    assert_eq!(t.feed_with_history(b"\n"), (1, Some(1)));
    let mut plain = Terminal::new(4, 1, 3).unwrap();
    plain.feed(b"\n\n");
    assert_eq!(plain.snapshot().unwrap(), t.snapshot().unwrap());
    let mut restored = Terminal::restore(&t.snapshot().unwrap()).unwrap();
    assert_eq!(restored.feed_with_history(b"\n"), (1, Some(1)));
    assert_eq!(restored.feed_with_history(b"\n\x1b[3J\n"), (6, None));
    assert_eq!(restored.feed_with_history(b"\x1bc\n"), (3, None));
    assert_eq!(restored.feed_with_history(b"\n"), (1, Some(1)));
}

#[test]
fn column_changes_invalidate_history_even_when_reversed() {
    let mut t = Terminal::new(80, 2, 8).unwrap();
    let change = b"\x1b[?3h\x1b[?3l";
    assert_eq!(t.feed_with_history(change), (change.len(), Some(0)));
    t.feed(b"A\r\nB\r\nC\x1b[?40h");
    assert_eq!(t.feed_with_history(change), (change.len(), None));
    t.feed(b"\x1b[?1049h");
    assert_eq!(t.feed_with_history(change), (change.len(), None));
    assert_eq!(t.feed_with_history(b""), (0, Some(0)));
}

#[test]
fn primary_screen_survives_alternate_history_clear() {
    let mut t = Terminal::new(4, 3, 4).unwrap();
    let data = b"A\r\nB\r\nC\r\nD\x1b[?1049h";
    assert_eq!(t.feed_with_history(data), (data.len(), Some(1)));
    let alt = b"\r\n\r\n\r\n\x1b[3J";
    assert_eq!(t.feed_with_history(alt), (alt.len(), Some(0)));
    assert!(t.is_alternate() && t.history().is_empty());
    let (history, rows) = t.primary_screen();
    assert_eq!(history[0].cells[0].text, "A");
    assert_eq!(rows[0].cells[0].text, "B");
    assert_eq!(rows[2].cells[0].text, "D");
    assert_eq!(t.take_dirty_rows(), vec![0, 1, 2]);
    t.feed(b"\x1b[?1049l");
    assert_eq!(t.primary_screen(), (t.history(), t.viewport()));
    let region = b"\x1b[2;3r\x1b[3;1H\n";
    assert_eq!(t.feed_with_history(region), (region.len(), Some(0)));
}

#[test]
fn top_aligned_scroll_keeps_history_above_a_fixed_footer() {
    for command in [b"\x1b[2S".as_slice(), b"\n\n", b"\x1bD\x1bD"] {
        let mut t = Terminal::new(4, 4, 2).unwrap();
        t.feed(b"A\r\nB\r\nC\r\nD\x1b[1;3r\x1b[3;2H");
        let cursor = t.cursor();
        t.take_dirty_rows();
        assert_eq!(t.feed_with_history(command), (command.len(), Some(2)));
        assert_eq!(t.cursor(), cursor);
        assert_eq!(t.take_dirty_rows(), vec![0, 1, 2]);
        assert_eq!(t.history()[0].cells[0].text, "A");
        assert_eq!(t.history()[1].cells[0].text, "B");
        assert_eq!(t.viewport()[0].cells[0].text, "C");
        assert_eq!(t.viewport()[3].cells[0].text, "D");
        assert_eq!(t.feed_with_history(b"\x1b[99S"), (5, Some(3)));
        assert_eq!(t.history().len(), 2);
        assert_eq!(t.viewport()[3].cells[0].text, "D");
    }
}

#[test]
fn deletions_and_inset_scroll_regions_do_not_append_history() {
    for prefix in [b"\x1b[2;3r".as_slice(), b"\x1b[?69h\x1b[2;3s", b"\x1b[?1049h"] {
        let mut t = Terminal::new(4, 4, 8).unwrap();
        t.feed(prefix);
        t.feed(b"\x1b[1;1HABCD");
        assert_eq!(t.feed_with_history(b"\x1b[2S"), (4, Some(0)));
        assert!(t.history().is_empty());
    }
    let mut t = Terminal::new(4, 4, 8).unwrap();
    t.feed(b"\x1b[1;3r");
    assert_eq!(t.feed_with_history(b"\x1b[2M"), (4, Some(0)));
    assert!(t.history().is_empty());
}

#[test]
fn cursor_edits_and_exact_replies() {
    let mut t = Terminal::new(4, 2, 0).unwrap();
    t.feed(b"abcd\x1b[A!\x1b[6n\x1b[K?\x1b[31mY");
    assert_eq!(t.plain_text(), "abc?\nY");
    t.feed(b"\x1b7\x1b[999999;999H\x1b[6n\x1b[5n\x1b8\x1b[?25l");
    assert_eq!(
        t.take_events(),
        vec![
            Event::PtyWrite(b"\x1b[1;4R".to_vec()),
            Event::PtyWrite(b"\x1b[2;4R".to_vec()),
            Event::PtyWrite(b"\x1b[0n".to_vec()),
        ]
    );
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
    assert_eq!(
        t.take_events(),
        vec![
            Event::Title("ok".to_string()),
            Event::Bell,
            Event::PtyWrite(b"\x1b[2;4R".to_vec()),
            Event::Reset
        ]
    );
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
    assert_eq!(
        t.take_events(),
        vec![Event::PtyWrite(b"\x1b[1;4R".to_vec())]
    );
    assert_eq!(t.feed(&[7; 257]), 256);
    assert_eq!(t.take_events().len(), 256);
    assert_eq!(t.feed(&[7]), 1);
}

#[test]
fn styles_and_background_erase() {
    let mut t = Terminal::new(8, 1, 0).unwrap();
    t.feed(b"\x1b[1;2;3;4;5;7;8;9;38;5;164;48;2;255;0;12mA\x1b[K");
    let row = &t.viewport()[0].cells;
    assert_eq!(
        row[0].style,
        Style {
            fg: Color::Indexed(164),
            bg: Color::Rgb(255, 0, 12),
            flags: 255,
            underline: 1,
            ..Style::plain()
        }
    );
    assert_eq!(row[1], Cell::blank(Color::Rgb(255, 0, 12)));
    t.feed(b"\x1b[22;23;24;25;27;28;29;39;49mB\x1b[31;44mC\x1b[92;107mD\x1b[mE");
    let row = &t.viewport()[0].cells;
    assert_eq!(row[1].style, Style::plain());
    assert_eq!(
        row[2].style,
        Style {
            fg: Color::Indexed(1),
            bg: Color::Indexed(4),
            ..Style::plain()
        }
    );
    assert_eq!(
        row[3].style,
        Style {
            fg: Color::Indexed(10),
            bg: Color::Indexed(15),
            ..Style::plain()
        }
    );
    assert_eq!(row[4].style, Style::plain());
}

#[test]
fn invalid_extended_colors_do_not_leak_attributes() {
    let mut t = Terminal::new(2, 1, 0).unwrap();
    t.feed(b"\x1b[38;5;256;48;2;1;2;999;38;2;1mA\x1b[38;2;1;2;3;48;5;8;999mB");
    assert_eq!(t.viewport()[0].cells[0].style, Style::plain());
    assert_eq!(
        t.viewport()[0].cells[1].style,
        Style {
            fg: Color::Rgb(1, 2, 3),
            bg: Color::Indexed(8),
            ..Style::plain()
        }
    );
}

#[test]
fn osc_dispatches_once_at_escape_across_snapshots() {
    let mut t = Terminal::new(8, 3, 0).unwrap();
    t.feed(b"\x1b]2;title\x1b");
    let mut restored = Terminal::restore(&t.snapshot().unwrap()).unwrap();
    assert_eq!(restored.take_events(), vec![Event::Title("title".into())]);
    restored.feed(b"\\X\x1b]2;next\x1b[2;1HY");
    assert_eq!(restored.take_events(), vec![Event::Title("next".into())]);
    assert_eq!(restored.plain_text(), "X\nY\n");

    // Older writers checkpointed between ESC and the final backslash.
    let mut old = Terminal::new(8, 3, 0).unwrap();
    old.feed(b"\x1b]2;pending");
    old.parser.state = parser::State::OscEsc;
    let pending = old.snapshot().unwrap();
    let mut interrupted = Terminal::restore(&pending).unwrap();
    interrupted.feed(b"[2;1HY");
    assert!(interrupted.take_events().is_empty());
    assert_eq!(interrupted.plain_text(), "\nY\n");

    let mut resumed = Terminal::restore(&pending).unwrap();
    assert!(resumed.take_events().is_empty());
    resumed.feed(b"\\");
    assert_eq!(resumed.take_events(), vec![Event::Title("pending".into())]);
}

#[test]
fn program_status_preserves_scope_and_terminator() {
    let mut t = Terminal::new(3, 1, 0).unwrap();
    t.feed(b"\x1b]7501; ? \x07\x1b]7501; ? \x1b\\\x1b]7501;?\x1b\\");
    assert_eq!(
        t.take_events(),
        vec![Event::ProgramStatus(Message::Query, Terminator::St)]
    );
    t.set_padded_queries(true);
    t.feed(b"\x1bc");
    assert_eq!(t.take_events(), vec![Event::Reset]);
    let data = b"\x1b]7501;state=blocked:id=task:kind=question:msg=SGk\x1b\\\x1b]7501;state=clear:id=task\x07\x1b]7501; ? \x07\x1b]7501;state=blocked:id=a//b\x07";
    for byte in data {
        t.feed(&[*byte]);
    }
    let mut report = osc7501::Report::new(osc7501::State::Blocked);
    report.id = Some("task".to_string());
    report.kind = Some(osc7501::Kind::Question);
    report.msg = Some("Hi".to_string());
    assert_eq!(
        t.take_events(),
        vec![
            Event::ProgramStatus(Message::Report(report), Terminator::St),
            Event::ProgramStatus(Message::Clear(Some("task".to_string())), Terminator::Bel),
            Event::ProgramStatus(Message::Query, Terminator::Bel),
        ]
    );
}

#[test]
fn host_events_and_opaque_payloads() {
    let mut t = Terminal::new(1, 1, 0).unwrap();
    for start in b"PX^_" {
        t.feed(&[27, *start]);
        t.feed(b"\x1b]7501;state=error\x07\x1b\\");
    }
    t.feed(b"\x1b[?2026h\x1b]7;file:///tmp\x07\x1b]133;A\x07\x1b]9;4;1;50\x07\x1b[?2026l");
    t.feed(b"\x1b]2;bad\x01\x07\x1b]2;\xff\x07\x1b]9;other\x07\x1b]0\x07");
    assert_eq!(
        t.take_events(),
        vec![
            Event::SynchronizedOutput(true),
            Event::WorkingDirectory("file:///tmp".to_string()),
            Event::Prompt("A".to_string()),
            Event::Progress("1;50".to_string()),
            Event::SynchronizedOutput(false),
        ]
    );
    assert_eq!(t.plain_text(), "");
}

#[test]
fn relative_motion_and_parser_recovery() {
    let mut t = Terminal::new(5, 3, 2).unwrap();
    t.feed(b"\x1b[B\x1b[99C1\x1b[2D2\x1b[1G3\x1b[3d4");
    assert_eq!(t.plain_text(), "\n3 2 1\n 4");
    t.feed(b"\x1bDX\x1bEY");
    assert_eq!(t.history().len(), 2);
    assert_eq!(t.plain_text(), " 4\n  X\nY");
    t.feed(b"\x1b[3J\x1b]2;abort\x18\x1b[H\x1b(B\x1b[?42h\x1b[99zZ");
    assert!(t.history().is_empty());
    assert!(t.take_events().is_empty());
    assert_eq!(t.plain_text(), "Z4\n  X\nY");
}

#[test]
fn alternate_screen_preserves_primary_and_history() {
    let mut t = Terminal::new(4, 2, 1).unwrap();
    t.feed(b"log\r\n\r\nA\x1b[?1049h\x1b[?1049hY");
    assert!(t.is_alternate());
    assert_eq!(t.plain_text(), "\n Y");
    t.feed(b"\r\nnew\r\n");
    assert!(t.history().is_empty());
    t.feed(b"\x1b[?1049l!");
    assert_eq!(t.plain_text(), "\nA!");
    assert_eq!(t.history().len(), 1);
}

#[test]
fn region_and_editing() {
    let mut t = Terminal::new(5, 4, 1).unwrap();
    t.feed(b"top\r\na\r\nb\r\nend\x1b[2;3r\x1b[3;1H\nnext");
    assert_eq!(t.plain_text(), "top\nb\nnext\nend");
    assert!(t.history().is_empty());
    t.feed(b"\r\x1b[@1\x1b[2P\x1b[99X");
    assert_eq!(t.plain_text(), "top\nb\n1\nend");
    t.feed(b"\x1b[2;2r\x1b[r\x1b[?7l1234567");
    assert_eq!(t.plain_text(), "12347\nb\n1\nend");
    t.feed(b"\x1b[?7h89");
    assert_eq!(t.plain_text(), "12347\n89\n1\nend");
}

#[test]
fn clusters_across_writes_and_style_changes() {
    let data = "e\u{301}👍🏽👨‍💻🇹🇼हिन्दी❤️";
    let mut t = Terminal::new(14, 1, 0).unwrap();
    for b in data.as_bytes() {
        t.feed(&[*b]);
    }
    assert_eq!(t.plain_text(), data);
    assert_eq!(t.cursor().x, 13);
    for x in [1, 3, 5, 7, 9, 11] {
        assert_eq!(t.viewport()[0].cells[x].kind, CellKind::Wide);
        assert_eq!(t.viewport()[0].cells[x + 1].kind, CellKind::Tail);
    }
    let mut t = Terminal::new(2, 1, 0).unwrap();
    t.feed("x\x1b[31m❤\u{301}".as_bytes());
    assert_eq!(t.viewport()[0].cells[1].text, "❤\u{301}");
    for _ in 0..100 {
        t.feed("\u{301}".as_bytes());
    }
    assert!(t.viewport()[0].cells[1].text.len() <= 128);
}

#[test]
fn wide_overwrite_wrap_and_erasure() {
    let mut t = Terminal::new(3, 2, 0).unwrap();
    t.feed("ab文".as_bytes());
    assert_eq!(t.viewport()[0].cells[2].kind, CellKind::Padding);
    assert_eq!(t.plain_text(), "ab\n文");
    t.feed(b"\x1b[2G!");
    assert_eq!(t.plain_text(), "ab\n !");
    t.feed("\r文\rQ".as_bytes());
    assert_eq!(t.plain_text(), "ab\nQ");
    t.feed("\r文\x1b[2G\x1b[K".as_bytes());
    assert_eq!(t.plain_text(), "ab\n");
    t.feed("\r文\r\x1b[X".as_bytes());
    assert_eq!(t.viewport()[1].cells[1].kind, CellKind::Blank);
    t.feed("\x1b[?7l\x1b[3G文".as_bytes());
    assert_eq!(t.plain_text(), "ab\n");
    let mut narrow = Terminal::new(1, 1, 0).unwrap();
    narrow.feed("\u{301}文".as_bytes());
    assert_eq!(narrow.plain_text(), "�");
}

#[test]
fn edit_across_wide_pairs_and_wrapped_padding() {
    let mut t = Terminal::new(5, 2, 0).unwrap();
    t.feed("中文風\x1b[H\x1b[P".as_bytes());
    assert_eq!(t.viewport()[0].cells[3].kind, CellKind::Blank);
    assert_eq!(t.plain_text(), " 文\n風");
    t.feed("\x1b[H中文!\x1b[2G\x1b[2P".as_bytes());
    assert_eq!(t.plain_text(), "  !\n風");
    t.feed(b"\x1b[?5J\x1b[1;2;3;4;5;6;7;8;9;1;2;3;4;5;6;7;8;9;1;2;3;4;5;6;7;8;9;1;2;3;4;5;6H");
    assert_eq!(t.cursor().x, 1);
}

#[test]
fn independent_underline_and_overline() {
    let mut t = Terminal::new(4, 1, 0).unwrap();
    t.feed(b"\x1b[4:3;58;2;255;80;80;53mA\x1b[4:0;59;55mB\x1b[4:5mC");
    t.feed(b"\x1b[4:7m\x1b[4:m\x1b[4:1:3mD");
    let cells = &t.viewport()[0].cells;
    assert_eq!(cells[0].style.flags, Style::UNDERLINE | Style::OVERLINE);
    assert_eq!(cells[0].style.underline_color, Color::Rgb(255, 80, 80));
    assert_eq!(cells[0].style.underline, 3);
    assert_eq!(cells[1].style, Style::plain());
    assert_eq!(cells[2].style.underline, 5);
    // An unknown variant selects a single underline. Incomplete and
    // overlong groups leave that fallback in place.
    assert_eq!(cells[3].style, Style { underline: 1, ..cells[2].style });
}

fn verify_pairs(row: &Row, cols: u16) {
    assert_eq!(row.cells.len(), cols as usize);
    for (x, cell) in row.cells.iter().enumerate() {
        assert!(cell.text.len() <= 128);
        match cell.kind {
            CellKind::Tail => assert!(x > 0 && row.cells[x - 1].kind == CellKind::Wide),
            CellKind::Wide => {
                assert!(x + 1 < row.cells.len() && row.cells[x + 1].kind == CellKind::Tail)
            }
            CellKind::Padding => assert_eq!(x + 1, row.cells.len()),
            _ => {}
        }
    }
}

#[test]
fn generated_edit_sequences_preserve_pairs_and_cursor() {
    // Mix edits with escapes and partial multibyte input. Inspect every
    // intermediate screen so a later clear cannot hide a broken row.
    let pieces: &[&[u8]] = &[
        b"\x1b[2G",
        b"\x1b[3G",
        b"\x1b[B",
        b"\x1b[A",
        b"\x08",
        b"\x09",
        b"\r",
        b"\n",
        b"\x1b[?1049h",
        b"\x1b[?1049l",
        b"\x1b[?7h",
        b"\x1b[?7l",
        b"\x1b[K",
        b"\x1b[1J",
        b"\x1b[@",
        b"\x1b[2P",
        b"\x1b[X",
        b"\x1b7",
        b"\x1b8",
        b"\xe2",
        b"X",
        b"Z",
        "文".as_bytes(),
        "風".as_bytes(),
        "👩‍💻".as_bytes(),
        "🇹🇼".as_bytes(),
        "❤".as_bytes(),
        "\u{fe0f}".as_bytes(),
        "\u{301}".as_bytes(),
        b"\x1b[6n",
    ];
    let mut seed = 7501u32;
    for cols in 1..=8 {
        let mut t = Terminal::new(cols, 3, 2).unwrap();
        let mut bytes = Vec::new();
        let mut events = Vec::new();
        for _ in 0..1000 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let piece = pieces[(seed >> 8) as usize % pieces.len()];
            bytes.extend_from_slice(piece);
            assert_eq!(t.feed(piece), piece.len());
            events.extend(t.take_events());
            let c = t.cursor();
            assert!(c.x < cols && c.y < 3 && (!c.pending || c.x + 1 == cols));
            for row in t.viewport() {
                verify_pairs(row, cols);
            }
            assert!(t.history().len() <= 2);
            for row in t.history() {
                verify_pairs(row, cols);
            }
        }
        let mut other = Terminal::new(cols, 3, 2).unwrap();
        let mut trace = Vec::new();
        for byte in bytes {
            assert_eq!(other.feed(&[byte]), 1);
            trace.extend(other.take_events());
        }
        assert_eq!(events, trace);
        assert_eq!(t, other);
    }
}

#[test]
fn margin_state_survives_wrap_mode_changes() {
    let mut t = Terminal::new(3, 2, 0).unwrap();
    t.feed(b"abc\x1b[?7ld");
    assert!(t.cursor().pending);
    assert_eq!(t.plain_text(), "abd\n");
    t.feed("界".as_bytes());
    assert!(!t.cursor().pending);
    t.feed("\rA界".as_bytes());
    assert!(t.cursor().pending);
    t.feed(b"\x1b[?7h!");
    assert_eq!(t.plain_text(), "A界\n!");
}

fn replies(data: &[u8], expected: &[&[u8]]) {
    let mut t = Terminal::new(8, 4, 0).unwrap();
    for b in data {
        assert_eq!(t.feed(&[*b]), 1);
    }
    assert_eq!(
        t.take_events(),
        expected
            .iter()
            .map(|s| Event::PtyWrite(s.to_vec()))
            .collect::<Vec<_>>()
    );
}
#[test]
fn device_and_mode_reports() {
    replies(
        b"\x1b[c\x1b[>0c\x1b[=c\x1b[?c",
        &[b"\x1b[?62;22c", b"\x1b[>1;10;0c", b"\x1bP!|00000000\x1b\\"],
    );
    replies(b"\x1b[?1;25l\x1b[?1h\x1b[?1$p\x1b[?7$p\x1b[?25$p\x1b[?1049h\x1b[?1049$p\x1b[?2027$p\x1b[?999$p\x1b[4$p\x1b[12$p\x1b[5$p\x1b[p\x1b[$p\x1b[h", &[
        b"\x1b[?1;1$y",b"\x1b[?7;1$y",b"\x1b[?25;2$y",b"\x1b[?1049;1$y",b"\x1b[?2027;1$y",b"\x1b[?999;0$y",b"\x1b[4;2$y",b"\x1b[12;1$y",b"\x1b[5;4$y"]);
}
#[test]
fn keyboard_flags_are_scoped_to_the_screen() {
    replies(b"\x1b[u\x1b[=4;9u\x1b[>32u\x1b[>2u\x1b[=1;2u\x1b[?u\x1b[?1049h\x1b[?u\x1b[?1049l\x1b[=2;3u\x1b[?u\x1b[=8u\x1b[>u\x1b[<u\x1b[?u\x1b[<9u\x1b[?u", &[b"\x1b[?3u", b"\x1b[?0u", b"\x1b[?1u", b"\x1b[?8u", b"\x1b[?0u"]);
    replies(&b"\x1b[>1u".repeat(20), &[]);
}

#[test]
fn keyboard_stack_evicts_oldest_and_resets_after_exhaustion() {
    let mut t = Terminal::new(4, 2, 0).unwrap();
    for flags in 1..=10 {
        t.feed(format!("\x1b[>{flags}u").as_bytes());
    }
    assert_eq!(t.keys, [3, 4, 5, 6, 7, 8, 9, 10]);
    t.feed(b"\x1b[<7u");
    assert_eq!(t.keys, [3]);
    t.feed(b"\x1b[<65535u");
    assert_eq!(t.keys, [0]);
    t.feed(b"\x1b[>31u\x1b[<2u");
    assert_eq!(t.keys, [0]);
}

#[test]
fn drain_before_multi_event_command() {
    let mut t = Terminal::new(8, 1, 0).unwrap();
    assert_eq!(t.feed(&[7; 255]), 255);
    assert!(t.resize_with_pixels(8, 1, 8, 16));
    let data = b"\x1b[?2026;2048h";
    assert_eq!(t.feed(data), data.len() - 1);
    assert_eq!(t.take_events().len(), 255);
    assert_eq!(t.feed(b"h"), 1);
    assert_eq!(t.take_events().len(), 2);
}

#[test]
fn request_status_strings() {
    replies(b"\x1bP$qm\x1b\\\x1b[2;3r\x1bP$qr\x1b\\\x1b[5 q\x1bP$q q\x1b\\\x1b[0 q\x1b[7 q\x1bP$qx\x1b\\\x1bP$qxyz\x1b\\",
        &[b"\x1bP1$r0m\x1b\\", b"\x1bP1$r2;3r\x1b\\", b"\x1bP1$r5 q\x1b\\", b"\x1bP0$r\x1b\\"]);
    replies(
        b"\x1b[1;2;3;4:3;5;7;8;9;53;31;100m\x1bP$qm\x1b\\\x1b[0;38;5;77;48;2;1;2;3m\x1bP$qm\x1b\\",
        &[
            b"\x1bP1$r0;1;2;3;4:3;53;5;7;8;9;31;100m\x1b\\",
            b"\x1bP1$r0;38:5:77;48:2::1:2:3m\x1b\\",
        ],
    );
}

#[test]
fn terminfo_capabilities() {
    replies(
        b"\x1bP+q4d73\x1b\\",
        &[b"\x1bP1+r4D73=5C455D35323B25703125733B25703225735C303037\x1b\\"],
    );
    replies(
        b"\x1bP+q5463;524742;436f;ff;1;0g;zz\x1b\\",
        &[
            b"\x1bP1+r5463\x1b\\",
            b"\x1bP1+r524742=38\x1b\\",
            b"\x1bP1+r436F=323536\x1b\\",
        ],
    );
    let mut t = Terminal::new(1, 1, 0).unwrap();
    t.feed(
        b"\x1bP+q73657472676266;73657472676262;536D756C78;7537;636C656172;637570;736D756C\x1b\\",
    );
    assert_eq!(t.take_events().len(), 7);
    t.feed(b"\x1bP+q5463;");
    t.feed(&[b'a'; 4096]);
    t.feed(b"\x1b\\");
    assert!(t.take_events().is_empty());
}

#[test]
fn drain_before_batched_capabilities() {
    let mut t = Terminal::new(1, 1, 0).unwrap();
    t.feed(&[7; 255]);
    let request = b"\x1bP+q5463;5463\x1b\\";
    assert_eq!(t.feed(request), request.len() - 2);
    assert_eq!(t.take_events().len(), 255);
    assert_eq!(t.feed(b"\x1b"), 1);
    assert_eq!(t.take_events().len(), 2);
    assert_eq!(t.feed(b"\\"), 1);
    assert!(t.take_events().is_empty());
}

#[test]
fn palette_exhaustion_and_cache_reads_preserve_cells() {
    let mut t = Terminal::new(257, 2, 0).unwrap();
    for n in 0..256 {
        t.feed(format!("\x1b[38;5;{n}mX").as_bytes());
    }
    for n in 0..256 {
        assert_eq!(t.viewport()[0].cells[n].style.fg, Color::Indexed(n as u8));
    }
    t.feed(b"\x1b[41m\r\n\n");
    assert_eq!(t.viewport()[1].cells[0].style.bg, Color::Indexed(1));
    t.feed(b"Y");
    assert_eq!(t.viewport()[1].cells[0].text, "Y");
}

#[test]
fn compact_wide_edits_match_expanded_rows() {
    for data in [
        "文界\x1b[2G語",
        "文界\x1b[2GX",
        "文界\rA",
        "abc文\t風",
        "é中",
        "한글かなカナ。Ａ",
    ] {
        let mut a = Terminal::new(12, 2, 0).unwrap();
        let mut b = Terminal::new(12, 2, 0).unwrap();
        a.feed(data.as_bytes());
        for row in b.viewport() {
            let _ = row.cells[0].kind;
        }
        for &byte in data.as_bytes() {
            b.feed(&[byte]);
        }
        assert_eq!(a, b);
    }
    for malformed in [b"\xe0\x80\x81", b"\xed\xa0\x80", b"\xe1\x80A"] {
        let mut a = Terminal::new(12, 1, 0).unwrap();
        let mut b = Terminal::new(12, 1, 0).unwrap();
        a.feed(malformed);
        for &byte in malformed {
            b.feed(&[byte]);
        }
        assert_eq!(a, b);
    }
}

#[test]
fn ascii_scan_respects_control_bytes_and_utf8_in_every_lane() {
    for pos in 0..16 {
        for b in [0, 7, 13, 27, 31, 32, 63, 126, 127, 128, 194, 255] {
            let mut bytes = [b'x'; 32];
            bytes[pos] = b;
            let mut t = Terminal::new(17, 2, 1).unwrap();
            t.feed(&bytes);
            let mut other = Terminal::new(17, 2, 1).unwrap();
            for row in other.viewport() {
                let _ = row.cells[0].kind;
            }
            for byte in bytes {
                other.feed(&[byte]);
            }
            assert_eq!(t, other);
        }
    }
}

#[test]
fn scroll_order_survives_short_writes_and_margin_changes() {
    let mut t = Terminal::new(4, 3, 2).unwrap();
    let mut data = b"A\r\nB\r\nC\r\nD".to_vec();
    data.extend_from_slice(&[7; 256]);
    data.extend_from_slice(b"\r\nE\x1b[2;3r\x1b[3;1H\nF");
    let done = t.feed(&data);
    assert_eq!(t.plain_text(), "B\nC\nD");
    assert_eq!(t.take_events().len(), 256);
    t.feed(&data[done..]);
    assert_eq!(t.plain_text(), "C\nE\nF");
    assert_eq!(t.history()[0].cells[0].text, "A");
    assert_eq!(t.history()[1].cells[0].text, "B");
}

#[test]
fn logical_grid_matches_aligned_rows_after_multiple_rotations() {
    let mut grid = Grid::new(1, 5);
    for i in 0..5 {
        grid[i].cells[0].text = i.to_string();
    }
    for n in 0..13 {
        for i in 0..5 {
            assert_eq!(grid[i].cells[0].text, ((i + n) % 5).to_string());
        }
        grid.scroll();
    }
    grid.align();
    assert_eq!(grid.rows[0].cells[0].text, "3");
    assert_eq!(grid.rows[4].cells[0].text, "2");
}

#[test]
fn paged_history_prunes_chronologically_and_survives_reset() {
    assert!(Terminal::with_history_pages(2, 1, 1, 0).is_none());
    assert!(Terminal::with_history_pages(2, 1, 1, usize::MAX).is_none());
    let mut t = Terminal::with_history_pages(2, 1, 4, 3).unwrap();
    t.feed(b"A\r\nB\r\nC\r\nD\r\n");
    assert_eq!(t.history().len(), 4);
    t.feed(b"E\r\n");
    assert_eq!(t.history().len(), 2);
    assert_eq!(t.history()[0].cells[0].text, "D");
    assert_eq!(t.history()[1].cells[0].text, "E");
    t.feed(b"F\r\nG\r\nH\r\n");
    assert_eq!(t.history().len(), 2);
    assert_eq!(t.history()[0].cells[0].text, "G");
    t.feed(b"\x1b[3J");
    assert!(t.history().is_empty() && t.grid.spare.is_empty());
    t.feed(b"\x1bc\n\n\n\n\n");
    assert_eq!(t.history().len(), 2);
    let mut t = Terminal::with_history_pages(2, 1, 1, 3).unwrap();
    t.feed(b"\n\n\n");
    assert_eq!(t.history().len(), 3);
    t.feed(b"\n");
    assert_eq!(t.history().len(), 1);
}

#[test]
fn bulk_writes_match_observed_cells_and_scalar_wraps() {
    let mut colored = Row::new(6, Color::Indexed(7));
    assert_eq!(colored.cells[5].style.bg, Color::Indexed(7));
    colored.cells.reset(Color::Default);
    assert!(colored.cells.wide(1, '文', Style::plain()));
    assert!(!colored.cells.wide(0, '語', Style::plain()));
    assert!(!colored.cells.wide(2, '語', Style::plain()));
    verify_pairs(&colored, 6);

    let data = b"\x1b[35mabcdefghi0123456789\x1b[mZ\r\n\x1b[4mtest\x1b[m0123456789".repeat(8);
    for cols in [1, 2, 7, 8, 9, 15, 16, 17, 63, 64, 96] {
        let mut fast = Terminal::new(cols, 3, 5).unwrap();
        let mut scalar = Terminal::new(cols, 3, 5).unwrap();
        fast.feed(&data);
        for &byte in &data {
            // A host may read the row between any two bytes. The expanded
            // representation uses the single-column model for every write.
            let y = scalar.cursor().y as usize;
            let _ = scalar.viewport()[y].cells[0].kind;
            scalar.feed(&[byte]);
        }
        assert_eq!(fast, scalar);
    }
}

#[test]
fn scrolling_and_line_edits_track_damage_and_history() {
    let mut t = Terminal::new(5, 5, 3).unwrap();
    t.feed(b"A\r\nB\r\nC\r\nD\r\nE\x1b[2;4r\x1b[2;3H");
    t.take_dirty_rows();
    t.feed(b"\x1b[41m\x1bM");
    assert_eq!(t.plain_text(), "A\n\nB\nC\nE");
    assert_eq!(t.take_dirty_rows(), vec![1, 2, 3]);
    assert_eq!(t.viewport()[1].cells[3].style.bg, Color::Indexed(1));
    assert_eq!(t.cursor().x, 2);
    t.feed(b"\x1b[3;3H\x1b[M");
    assert_eq!(t.plain_text(), "A\n\nC\n\nE");
    assert_eq!(t.take_dirty_rows(), vec![2, 3]);
    assert_eq!(t.cursor().x, 0);
    t.feed(b"\x1b[L\x1b[S\x1b[T\x1bM");
    assert!(t.history().is_empty());
    assert_eq!(t.cursor().y, 1);
    t.feed(b"\x1b[5;2H\x1b[99L\x1b[99M");
    assert_eq!(t.cursor().x, 1);
    t.feed(b"\x1b[r\x1b[M");
    assert!(t.history().is_empty());
    t.feed(b"\x1b[2S");
    assert_eq!(t.history().len(), 2);
    t.feed(b"\x1b[?1049h\x1b[99S");
    assert!(t.history().is_empty());
}

#[test]
fn cursor_reports_track_origin_and_global_margins() {
    replies(
        b"\x1b[2;3r\x1b[?6h\x1b[?6$p\x1b[3;2H\x1b[6n\x1b[s\x1b[?6l\x1b[u\x1b[?6n",
        &[b"\x1b[?6;1$y", b"\x1b[2;2R", b"\x1b[?2;2;1R"],
    );
    let mut t = Terminal::new(8, 5, 0).unwrap();
    t.feed(b"\x1b[2;4r\x1b[?6h\x1b[?1049h\x1b[3;4r\x1b[?1049l\x1b[6n");
    assert_eq!(
        t.take_events(),
        vec![Event::PtyWrite(b"\x1b[1;1R".to_vec())]
    );
    t.feed(b"\x1b[99d\x1b[3\x60\x1b[2aX\x1b[99FZ\x1b[99EY");
    assert_eq!(t.plain_text(), "\n\nZ\nY   X\n");
    t.feed(b"\x1b[?6l\x1b[99A\x1b[5;1H\x1b[99e");
    assert_eq!(t.cursor().y, 4);
}

#[test]
fn vertical_relative_obeys_origin_but_down_obeys_margins() {
    let mut t = Terminal::new(8, 8, 0).unwrap();
    t.feed(b"\x1b[2;4r\x1b[3;1H\x1b[99B");
    assert_eq!(t.cursor().y, 3);
    t.feed(b"\x1b[99e");
    assert_eq!(t.cursor().y, 7);
    t.feed(b"\x1b[?6h\x1b[99e");
    assert_eq!(t.cursor().y, 3);
}

#[test]
fn visiting_rows_preserves_compact_storage_and_all_columns() {
    let mut t = Terminal::new(7, 1, 0).unwrap();
    t.feed("a\x1b[31m界b".as_bytes());
    assert_eq!(t.plain_text(), "a界b");
    let row = &t.viewport()[0];
    let mut visited = Vec::new();
    row.cells.visit(|kind, text, style| {
        visited.push(Cell {
            annotation: Annotation::default(),
            kind,
            text: text.to_string(),
            style,
        });
    });
    assert_eq!(visited.len(), 7);
    assert_eq!(visited[2].kind, CellKind::Tail);
    assert_eq!(visited[1].style.fg, Color::Indexed(1));
    assert!(t.grid[0].cells.single(4, 'C', Style::plain()));
    t.feed("\u{301}".as_bytes());
    assert_eq!(t.plain_text(), "a界b\u{301}C");
    let mut count = 0;
    t.viewport()[0]
        .cells
        .visit(|_, text, _| count += text.len());
    assert_eq!(count, 10);
}

#[test]
fn wide_runs_match_incremental_input_at_every_split() {
    let mut bytes = "A\x1b[34m漢字語言，かな한글。€風\u{301}\r界界\x1b[2G文字"
        .as_bytes()
        .to_vec();
    bytes.extend_from_slice(b"\xe0\x80\x80\x1b[?7l");
    bytes.extend_from_slice("中文測試\x1b[?7h語\x1b[6n".as_bytes());
    for cols in [1, 2, 3, 6, 9, 32] {
        let mut reference = Terminal::new(cols, 3, 4).unwrap();
        for &byte in &bytes {
            reference.feed(&[byte]);
        }
        for cut in 0..=bytes.len() {
            let mut t = Terminal::new(cols, 3, 4).unwrap();
            assert_eq!(t.feed(&bytes[..cut]), cut);
            assert_eq!(t.feed(&bytes[cut..]), bytes.len() - cut);
            assert_eq!(t, reference);
        }
    }
}

#[test]
fn unicode_grapheme_break_conformance() {
    let mut count = 0;
    let mut state = GraphemeState::new();
    for &item in breaks::VECTORS {
        if item & (1 << 22) != 0 {
            count += 1;
            state = GraphemeState::new();
        }
        let ch = char::from_u32(item & 0x1fffff).unwrap();
        assert_eq!(state.push(ch), item & (1 << 21) != 0);
    }
    assert_eq!(count, 766);
}

#[test]
fn grapheme_presentation_obeys_context_and_variation_selectors() {
    for cluster in [
        "ᄀ가",
        "각",
        "क्‍ष",
        "👩🏾‍💻",
        "🇹🇼",
        "กำ",
        "\u{600}界",
        "\u{600}\u{600}Ā",
        "🏴\u{e0067}\u{e007f}",
    ] {
        let mut t = Terminal::new(8, 2, 0).unwrap();
        t.feed(cluster.as_bytes());
        assert_eq!(t.viewport()[0].cells[0].text, cluster);
        let mut split = Terminal::new(8, 2, 0).unwrap();
        for b in cluster.as_bytes() {
            split.feed(&[*b]);
        }
        assert_eq!(t, split);
    }
    let mut t = Terminal::new(8, 2, 0).unwrap();
    t.feed("A️☕︎\u{200b}".as_bytes());
    assert_eq!(t.plain_text(), "A☕︎\n");
    assert_eq!(t.cursor().x, 2);
    t.feed("\x1b[?2027l👨‍💻".as_bytes());
    assert_eq!(t.cursor().x, 6);
    t.feed("\x1b[?7lX\x1b[?7hY".as_bytes());
    assert!(t.cursor().pending);
}

#[test]
fn resize_is_atomic_and_preserves_parser_and_damage() {
    let mut t = Terminal::new(8, 4, 4).unwrap();
    t.take_dirty_rows();
    assert!(!t.resize(0, 1));
    assert!(!t.resize(1, 0));
    assert!(!t.resize(65535, 65535));
    assert_eq!(t.dimensions(), (8, 4));
    t.feed(b"\x1b[14t\x1b[18t\x1b[99t");
    assert!(t.take_events().is_empty());
    assert!(t.resize_with_pixels(8, 4, 10, 21));
    assert!(t.take_dirty_rows().is_empty());
    t.feed(b"\x1b[?2048h\x1b[?2026h");
    assert_eq!(
        t.take_events(),
        vec![
            Event::PtyWrite(b"\x1b[48;4;8;84;80t".to_vec()),
            Event::SynchronizedOutput(true)
        ]
    );
    t.feed(&[7; 255]);
    assert!(!t.resize(6, 3));
    assert_eq!(t.dimensions(), (8, 4));
    assert_eq!(t.take_events().len(), 255);
    t.feed(b"abc\xe7");
    assert!(t.resize(6, 3));
    assert_eq!(t.take_dirty_rows(), vec![0, 1, 2]);
    t.feed(b"\x95\x8c\x1b[14t\x1b[16t\x1b[18t\x1b[99t");
    assert_eq!(t.plain_text(), "abc界\n\n");
    assert_eq!(
        t.take_events(),
        vec![
            Event::SynchronizedOutput(false),
            Event::PtyWrite(b"\x1b[48;3;6;63;60t".to_vec()),
            Event::PtyWrite(b"\x1b[4;63;60t".to_vec()),
            Event::PtyWrite(b"\x1b[6;21;10t".to_vec()),
            Event::PtyWrite(b"\x1b[8;3;6t".to_vec())
        ]
    );
}

#[test]
fn resize_reflows_clusters_and_saved_positions() {
    let mut t = Terminal::new(8, 4, 4).unwrap();
    t.feed("1234567\x1b[32m界e\u{301}".as_bytes());
    assert!(t.resize(4, 4));
    assert_eq!(t.viewport()[1].cells[3].kind, CellKind::Padding);
    assert_eq!(t.viewport()[2].cells[0].style.fg, Color::Indexed(2));
    assert!(t.resize(12, 4));
    assert_eq!(t.plain_text(), "1234567界e\u{301}\n\n\n");
    assert_eq!(t.cursor().x, 10);
    t.feed(b"\x1bcabcdef\x1b7g\x1b[H");
    assert!(t.resize(4, 3));
    t.feed(b"\x1b8");
    assert_eq!((t.cursor().x, t.cursor().y), (2, 1));
    t.feed(b"\x1bcabcd");
    assert!(t.resize(8, 4));
    assert!(!t.cursor().pending);
    assert_eq!(t.cursor().x, 4);
}

#[test]
fn reflow_clips_saved_blanks_but_tracks_text_and_the_live_cursor() {
    for (text, live, saved) in [
        ("abcdef\x1b7", (1, 1), (4, 0)),
        ("abcdef\x1b7g", (2, 1), (1, 1)),
        ("abcdefgh\x1b7", (3, 1), (3, 1)),
        ("abcdefghijklmno\x1b7", (0, 3), (4, 1)),
    ] {
        let mut t = Terminal::new(8, 4, 128).unwrap();
        t.feed(text.as_bytes());
        assert!(t.resize(5, 4));
        assert_eq!((t.cursor.x, t.cursor.y), live);
        t.feed(b"\x1b8");
        assert_eq!((t.cursor.x, t.cursor.y), saved);
        assert!(!t.cursor.pending);
    }
}

#[test]
fn hidden_primary_reflows_before_height_growth_and_restores_the_saved_pin() {
    for (mode, width, height, next, entry, after, history) in [
        (47, 5, 3, 4, (3, 0), (2, 1), 12),
        (1049, 5, 3, 4, (2, 0), (1, 1), 12),
        (47, 9, 5, 10, (4, 0), (5, 0), 5),
        (1049, 9, 5, 10, (1, 1), (1, 1), 5),
    ] {
        let mut t = Terminal::with_ghostty_history(width, height, 128).unwrap();
        t.feed(&b"primary text\r\n".repeat(5));
        t.feed(format!("\x1b[1;2H\x1b[?{mode}hALT").as_bytes());
        assert!(t.resize(next, height));
        let restored = Terminal::restore(&t.snapshot().unwrap()).unwrap();
        for mut screen in [t, restored] {
            assert!(screen.resize(next, height + 1));
            screen.feed(format!("\x1b[?{mode}l").as_bytes());
            assert_eq!((screen.cursor.x, screen.cursor.y), entry);
            assert!(screen.resize(width, height));
            assert_eq!((screen.cursor.x, screen.cursor.y), after);
            assert_eq!(screen.history().len(), history);
        }
    }
}

#[test]
fn hidden_primary_tracks_rows_pulled_from_history() {
    for mode in [47, 1047, 1049] {
        let mut t = Terminal::with_ghostty_history(8, 3, 5).unwrap();
        t.feed(&b"x\r\n".repeat(9));
        t.feed(format!("\x1b[?{mode}h\x1b[Halt").as_bytes());
        for rows in [2, 6, 4] {
            assert!(t.resize(8, rows));
        }
        t.feed(format!("\x1b[?{mode}l").as_bytes());
        assert_eq!(t.history().len(), 6);
        assert_eq!(t.plain_text(), "x\nx\nx\n");
        let expected = if mode == 1049 { (0, 3) } else { (3, 0) };
        assert_eq!((t.cursor().x, t.cursor().y), expected);
    }
}

#[test]
fn resize_alternate_clips_and_primary_reflows() {
    let mut t = Terminal::new(8, 4, 3).unwrap();
    t.feed(b"abcdef\x1b[?1049h\x1b[H123456");
    assert!(t.resize(4, 3));
    assert_eq!(t.plain_text(), "1234\n\n");
    assert!(t.history().is_empty());
    t.feed(b"\x1b[?1049l");
    assert_eq!(t.plain_text(), "abcd\nef\n");
    assert_eq!(t.cursor().x, 3);
    t.feed(b"\r\x1b[?1049l");
    assert_eq!(t.cursor().x, 3);
    t.feed(b"\x1b[?7l");
    assert!(t.resize(2, 3));
    assert_eq!(t.plain_text(), "ab\nef\n");
}

#[test]
fn resize_tracks_history_and_repairs_single_column_edits() {
    let mut t = Terminal::with_history_pages(8, 4, 3, 2).unwrap();
    t.feed(b"1\r\n2\r\n3\r\n4\r\n5");
    assert!(t.resize(8, 2));
    assert_eq!(t.history().len(), 3);
    assert_eq!(t.plain_text(), "4\n5");
    assert!(t.resize(8, 6));
    assert_eq!(t.plain_text(), "1\n2\n3\n4\n5\n");
    t.feed("\x1bc1234567界語abcdef".as_bytes());
    assert!(t.resize(1, 2));
    assert!(t.history().len() <= 3);
    for row in t.history().iter().chain(t.viewport().iter()) {
        verify_pairs(row, 1);
    }
    assert!(t.resize(4, 3));
    t.feed(b"\n\n\n");
}

#[test]
fn full_pages_recycle_rows_without_reordering_the_retained_suffix() {
    for page in 1..=5 {
        let mut t = Terminal::with_history_pages(4, 2, 5, page).unwrap();
        let mut expected = Vec::new();
        t.feed(b"A\r\nB");
        for ch in b'C'..=b'Z' {
            if expected.len() == 5 {
                expected.drain(..page);
            }
            expected.push(ch - 2);
            t.feed(&[b'\r', b'\n', ch]);
            let actual: Vec<_> = t.history().iter().map(|r| r.cells[0].text.as_bytes()[0]).collect();
            assert_eq!(actual, expected);
            assert_eq!(t.history.len() + t.grid.spare.len(), ((ch - b'B') as usize).min(5));
        }
    }
}

#[test]
fn reflow_evicts_whole_pages_and_keeps_the_viewport_suffix() {
    for (limit, page, retained, expected) in [
        (0, 3, 0, "opqr"),
        (4, 1, 4, "ghijklmnopqr"),
        (4, 2, 3, "ijklmnopqr"),
        (1, 3, 1, "mnopqr"),
    ] {
        let mut t = Terminal::with_history_pages(6, 3, limit, page).unwrap();
        t.feed(b"abcdefghijklmnopqr");
        assert!(t.resize(2, 2));
        assert_eq!(t.history().len(), retained);
        assert_eq!(t.logical_text(), expected);
        assert_eq!(t.plain_text(), "op\nqr");
        assert_eq!((t.cursor().x, t.cursor().y), (1, 1));
    }
}

#[test]
fn resize_keeps_bottom_distance_and_resets_scrolled_anchors() {
    let mut t = Terminal::new(10, 3, 10).unwrap();
    t.feed(b"xxxxxxxxxxxxxxxxxxxxxxxx\r\nyyyyyyyyyyy");
    assert!(t.resize(8, 6));
    assert_eq!(t.history().len(), 2);
    assert_eq!(t.cursor().y, 2);
    assert!(t.resize(10, 7));
    t.feed(b"\x1b8");
    assert_eq!((t.cursor().x, t.cursor().y), (0, 0));
    t.feed(b"\x1bcab\x1b7cdefghijklmno\x1b8");
    assert!(t.resize(4, 2));
    assert_eq!((t.cursor().x, t.cursor().y), (0, 0));
    t.feed(b"\x1b8");
    assert_eq!((t.cursor().x, t.cursor().y), (0, 0));
    t.feed(b"\x1bc\x1b[44m123");
    assert!(t.resize(8, 2));
    t.feed("界".as_bytes());
    assert!(t.resize(4, 2));
    assert_eq!(t.viewport()[0].cells[3].style.bg, Color::Default);
    t.feed(b"\x1b[?7l");
    assert!(t.resize(4, 5));
}

#[test]
fn unicode_prepend_and_terminal_latin1_display_are_distinct() {
    for ch in ['A', 'é', 'ÿ'] {
        let mut state = GraphemeState::new();
        assert!(state.push('\u{600}'));
        assert!(!state.push(ch));
        let mut t = Terminal::new(8, 2, 0).unwrap();
        t.feed("\u{600}\u{600}".as_bytes());
        assert_eq!(t.cursor().x, 1);
        t.feed(ch.to_string().as_bytes());
        assert_eq!(t.viewport()[0].cells[0].text, "\u{600}\u{600}");
        assert_eq!(t.viewport()[0].cells[1].text, ch.to_string());
        assert_eq!(t.cursor().x, 2);
    }
}

#[test]
fn resize_accounts_for_evicted_continuations() {
    for limit in [0, 3] {
        let mut t = Terminal::new(6, 3, limit).unwrap();
        t.feed(b"abcdefghijklmnopqrs");
        t.feed(b"\x1b[3J");
        assert!(t.history().is_empty());
        assert!(t.resize(3, 6));
        assert_eq!(t.plain_text(), "jkl\nmno\npqr\ns\n\n");
        assert_eq!((t.cursor().x, t.cursor().y), (1, 3));
    }
}

#[test]
fn repeated_resize_preserves_grid_invariants_under_edits() {
    let mut seed = 17u32;
    let pieces = [
        "abcde",
        "界🙂",
        "e\u{301}",
        "각",
        "\x1b[44m",
        "\x1b[0m",
        "\x1b[?1049h",
        "\x1b[?1049l",
        "\x1b[?7l",
        "\x1b[?7h",
        "\x1b7",
        "\x1b8",
        "\x1b[2;4r",
        "\x1b[99;99H",
        "\n",
        "\x1b[P",
        "\x1b[2J",
    ];
    for limit in [0, 7] {
        let mut t = Terminal::with_history_pages(8, 4, limit, 3).unwrap();
        for _ in 0..1000 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let piece = pieces[(seed >> 16) as usize % pieces.len()].as_bytes();
            assert_eq!(t.feed(piece), piece.len());
            let cols = 1 + (seed % 11) as u16;
            let rows = 1 + ((seed >> 8) % 6) as u16;
            assert!(t.resize(cols, rows));
            assert_eq!(t.viewport().len(), rows as usize);
            assert!(t.history().len() <= limit);
            assert!(!t.is_alternate() || t.history().is_empty());
            let c = t.cursor();
            assert!(c.x < cols && c.y < rows && (!c.pending || c.x + 1 == cols));
            for row in t.history().iter().chain(t.viewport()) {
                verify_pairs(row, cols);
            }
        }
    }
}

#[test]
fn ghostty_history_tracks_width_without_inflating_the_requested_limit() {
    let mut t = Terminal::with_ghostty_history(96, 3, 1).unwrap();
    assert_eq!(t.budget.limit(), 478);
    assert!(t.resize(1, 2));
    assert_eq!(t.budget.limit(), 23218);
    t.feed(b"\x1bc");
    assert!(t.resize(80, 3));
    assert_eq!(t.budget.limit(), 573);
    t.feed(&[10; 575]);
    assert_eq!(t.history().len(), 573);
    t.feed(b"\n");
    assert_eq!(t.history().len(), 1);
    assert!(!t.resize(0, 4));
    assert_eq!(t.budget.limit(), 573);
    assert!(t.resize(132, 4));
    assert_eq!(t.budget.limit(), 349);
    assert_eq!(HistoryBudget::ghostty(1, u16::MAX).limit(), 1);
    assert!(Terminal::with_ghostty_history(96, 3, usize::MAX).is_none());
    let mut fixed = Terminal::with_history_pages(40, 4, 3, 7).unwrap();
    assert!(fixed.resize(80, 4));
    assert_eq!(fixed.budget.limit(), 7);
    let mut capped = Terminal::with_ghostty_history(80, 3, 1000).unwrap();
    assert!(!capped.resize(1200, 4));
    assert_eq!(capped.budget.page_rows, 573);
}

#[test]
fn height_eviction_preserves_the_hidden_primary_suffix() {
    let mut hidden = Terminal::with_history_pages(4, 3, 3, 3).unwrap();
    hidden.feed(b"a\r\nb\r\nc\r\nd\r\ne\r\nf\x1b[?1049h");
    assert!(hidden.resize(4, 2));
    hidden.feed(b"\x1b[?1049l");
    assert!(hidden.grid.spare.is_empty());
    assert_eq!(hidden.logical_text(), "d\ne\nf");
}

#[test]
fn height_shrink_matches_page_eviction_across_both_buffers() {
    for page in 1..=5 {
        for prior in 0..=5 {
            for height in 1..=8 {
                let mut t = Terminal::with_history_pages(2, 9, 5, page).unwrap();
                // Alternate soft and hard breaks to distinguish the last
                // discarded row from its neighbors at the buffer boundary.
                for i in 0..9 + prior {
                    if i != 0 && i % 2 == 0 {
                        t.feed(b"\r\n");
                    }
                    t.feed(&[b'A' + i, b'!']);
                }
                let mut expected: Vec<_> = t.history().iter().chain(t.viewport()).cloned().collect();
                let mut continued = false;
                while expected.len() > 5 + height {
                    continued = expected[page - 1].wrapped;
                    expected.drain(..page);
                }
                assert!(t.resize(2, height as u16));
                assert_eq!(t.grid.continued, continued);
                assert!(t.grid.spare.len() + t.history().len() <= 5);
                assert_eq!(t.history().len(), expected.len() - height);
                assert!(t.history().iter().chain(t.viewport()).eq(expected.iter()));
            }
        }
    }
}

#[test]
fn screens_without_history_reuse_clean_rows_and_release_old_widths() {
    for alt in [false, true] {
        let mut t = Terminal::new(8, 6, if alt { 10 } else { 0 }).unwrap();
        if alt {
            t.feed(b"primary\x1b[?1049h\x1b[H");
        }
        t.feed(b"\x1b[31mold\r\ntext\r\nkeep\r\nhere\x1b[42m\x1b[J");
        let prior = t.grid[0].cells.storage.codes.as_ptr();
        assert_eq!(t.grid[0].cells[0].text, "o");
        assert!(t.resize(8, 2));
        assert_eq!(t.plain_text(), "keep\nhere");
        assert!(t.history().is_empty());
        assert_eq!(t.grid.spare.len(), 4);
        assert!(t.grid.spare.iter().all(|s| s.blank && !s.row.wrapped
            && s.row.cells.is_plain_blank() && s.row.cells.compact_snapshot().is_some()));
        let bytes = t.snapshot().unwrap();
        let mut restored = Terminal::restore(&bytes).unwrap();
        assert!(restored.grid.spare.is_empty());
        assert!(restored.resize(8, 6));
        assert!(t.resize(8, 6));
        assert_eq!(t.snapshot().unwrap(), restored.snapshot().unwrap());
        assert!(t.viewport()[2..].iter().any(|r| r.cells.storage.codes.as_ptr() == prior));
        assert!(t.resize(8, 2));
        assert!(t.resize(7, 2));
        assert!(t.grid.spare.is_empty());
        if alt {
            t.feed(b"\x1b[?1049l");
            assert!(t.plain_text().starts_with("primary"));
        }
    }
}

#[test]
fn resize_pool_limits_rows_and_code_capacity_on_both_screens() {
    for (width, cached) in [(8, 64), (512, 32), (16385, 0)] {
        let height = if width > 512 { 3 } else { 80 };
        let mut t = Terminal::new(width, height, 0).unwrap();
        t.feed(b"\x1b[?47h");
        assert!(t.resize(width, 1));
        assert_eq!(t.grid.spare.len(), cached);
        t.feed(b"\x1b[?47l");
        assert_eq!(t.grid.spare.len(), cached);
        assert!(t.resize(width, height));
        assert!(t.grid.spare.is_empty());
    }
    let mut t = Terminal::new(400, 5, 0).unwrap();
    t.feed(b"a\r\nb\r\nc\r\nd\r\ne");
    assert!(t.resize(8, 5));
    assert!(t.resize(8, 1));
    assert!(t.grid.spare.is_empty());
}

#[test]
fn height_cycles_reuse_only_unneeded_history_capacity() {
    let mut t = Terminal::with_history_pages(8, 6, 3, 1).unwrap();
    t.feed(b"header\x1b[42m\x1b[J");
    assert!(t.resize(8, 2));
    assert_eq!(t.grid.spare.len(), 3);
    let recycled = t.grid.spare.last().unwrap().row.cells.storage.codes.as_ptr();
    assert!(t.resize(8, 6));
    assert_eq!(t.grid[2].cells.storage.codes.as_ptr(), recycled);
    assert!(t.grid.spare.is_empty());
    assert!(t.viewport()[2..].iter().all(|row| row.cells.is_plain_blank() && !row.wrapped));
    assert!(t.resize(8, 2));
    assert!(t.resize(6, 2));
    assert!(t.grid.spare.is_empty());
    t.feed(b"\r\n1\r\n2\r\n3\r\n4");
    assert!(t.resize(6, 1));
    assert!(t.history.len() + t.grid.spare.len() <= 3);
}

#[test]
fn height_growth_resets_evicted_rows_and_reuses_trimmed_blanks() {
    let mut t = Terminal::with_history_pages(8, 2, 4, 4).unwrap();
    t.feed(b"A\r\nB\r\nC\r\nD\r\nE\r\nF\r\nG");
    assert_eq!(t.grid.spare.len(), 3);
    assert!(t.grid.spare.iter().all(|slot| !slot.blank));
    // Moving the cursor off the last row grows below it, leaving history in place.
    t.feed(b"\x1b[H");
    assert!(t.resize(8, 6));
    assert_eq!(t.plain_text(), "F\nG\n\n\n\n");
    assert!(t.resize(8, 2));
    assert!(t.grid.spare.iter().all(|slot| slot.blank));
    assert!(t.resize(8, 5));
    assert!(t.viewport()[2..].iter().all(|r| r.cells.is_plain_blank() && !r.wrapped));
}

#[test]
fn height_trim_keeps_a_nonblank_cell_at_every_compact_offset() {
    for width in [1, 7, 8, 9, 31, 32, 33, 96] {
        for x in 0..width {
            let mut t = Terminal::new(width, 3, 3).unwrap();
            t.feed(format!("\x1b[3;{}HZ\x1b[H", x + 1).as_bytes());
            assert!(t.resize(width, 2));
            assert_eq!(t.viewport()[1].cells[x as usize].text, "Z");
            assert_eq!(t.history().len(), 1);
        }
    }
}

#[test]
fn height_changes_retain_storage_for_compact_and_expanded_rows() {
    let mut t = Terminal::new(12, 4, 10).unwrap();
    t.feed(b"\x1b[31mone\r\ntwo\r\nthree\r\nfour");
    assert_eq!(t.grid[1].cells[0].text, "t");
    let first = std::ptr::from_ref(&*t.grid[0].cells.storage);
    let second = std::ptr::from_ref(&*t.grid[1].cells.storage);
    for _ in 0..4 {
        assert!(t.resize(12, 2));
        assert_eq!(std::ptr::from_ref(&*t.history[0].cells.storage), first);
        assert_eq!(std::ptr::from_ref(&*t.history[1].cells.storage), second);
        assert!(t.resize(12, 4));
        assert_eq!(std::ptr::from_ref(&*t.grid[0].cells.storage), first);
        assert_eq!(std::ptr::from_ref(&*t.grid[1].cells.storage), second);
        assert!(t.grid[0].cells.compact_snapshot().is_some());
        assert!(t.grid[1].cells.compact_snapshot().is_none());
        assert_eq!(t.plain_text(), "one\ntwo\nthree\nfour");
    }
}

#[test]
fn height_only_resize_moves_compact_rows_and_keeps_cursor_anchors() {
    let mut t = Terminal::with_history_pages(6, 5, 3, 2).unwrap();
    t.feed(b"a\r\nb\r\nc\r\nd\r\ne\x1b7\r\nf\r\ng");
    assert!(t.resize(6, 2));
    assert_eq!(t.history().len(), 3);
    assert!(t.history[2].cells.single(1, '!', Style::plain()));
    assert!(t.resize(6, 6));
    assert_eq!(t.plain_text(), "c\nd\ne!\nf\ng\n");
    t.feed(b"\x1b8");
    assert_eq!((t.cursor().x, t.cursor().y), (1, 4));
    assert!(t.resize(6, 7));
    assert_eq!(t.cursor().y, 4);
}

#[test]
fn width_change_reuses_hard_lines_and_repairs_clipped_wide_cells() {
    let mut t = Terminal::new(8, 4, 0).unwrap();
    t.feed(b"\x1b[31mcolored\r\ntext");
    assert!(t.resize(12, 3));
    assert!(t.grid[0].cells.single(7, '!', Style::plain()));
    assert_eq!(t.viewport()[0].cells[0].style.fg, Color::Indexed(1));
    assert_eq!(t.plain_text(), "colored!\ntext\n");
    for text in ["123界", "123界\u{301}"] {
        let mut alt = Terminal::new(8, 3, 0).unwrap();
        alt.feed(b"\x1b[?1049h");
        alt.feed(text.as_bytes());
        assert!(alt.resize(4, 3));
        assert_eq!(alt.viewport()[0].cells[3].kind, CellKind::Blank);
        verify_pairs(&alt.viewport()[0], 4);
    }
    let mut alt = Terminal::new(8, 3, 0).unwrap();
    alt.feed("\x1b[?1049h1234567界".as_bytes());
    assert!(alt.resize(10, 3));
    assert_eq!(alt.viewport()[0].cells[7].kind, CellKind::Blank);
}

#[test]
fn compact_reflow_matches_materialized_rows_and_tracks_both_cursors() {
    for text in [
        "abcdef\x1b7ghijklmnopqrst",
        "\x1b[32mabcdef界語xyz\x1b7pqrstu",
        "\x1b[32mabcdefgh\x1b[31mijklmnopqr",
        "abcd界語界語e\u{301}xyz",
    ] {
        for width in [1, 3, 4, 6, 10, 16] {
            let mut compact = Terminal::new(8, 4, 4).unwrap();
            let mut expanded = Terminal::new(8, 4, 4).unwrap();
            for t in [&mut compact, &mut expanded] {
                t.feed(text.as_bytes());
            }
            for row in expanded.viewport() {
                verify_pairs(row, 8);
            }
            for t in [&mut compact, &mut expanded] {
                assert!(t.resize(width, 5));
                t.feed(b"\x1b8!\x1b[6n");
                assert!(t.resize(9, 6));
            }
            assert_eq!(compact, expanded);
        }
    }
    let mut t = Terminal::new(8, 3, 0).unwrap();
    t.feed(b"abcdefghijklmnop");
    assert!(t.resize(5, 4));
    assert!(t.grid[1].cells.single(0, '!', Style::plain()));
    assert_eq!(t.plain_text(), "abcde\n!ghij\nklmno\np");
}

#[test]
fn growing_without_wrap_preserves_history_above_a_positioned_cursor() {
    for cols in [6, 8, 12] {
        let mut t = Terminal::new(8, 4, 10).unwrap();
        t.feed(b"1\r\n2\r\n3\r\n4\r\n5\r\n6\x1b[?7l\x1b[H");
        assert!(t.resize(cols, 8));
        assert_eq!(t.history().len(), 2);
        assert_eq!(t.plain_text(), "3\n4\n5\n6\n\n\n\n");
        assert_eq!(t.cursor().y, 0);
    }
}

#[test]
fn character_edits_reset_wrap_and_clear_wide_spacers() {
    for edit in [b'P', b'X'] {
        let mut t = Terminal::new(5, 3, 0).unwrap();
        t.feed("abcd界1234\x1b[2;1H\x1b[".as_bytes());
        t.take_dirty_rows();
        t.feed(&[edit]);
        assert_eq!(t.take_dirty_rows(), vec![0, 1]);
        assert!(t.viewport()[0].wrapped);
        assert_eq!(t.viewport()[0].cells[4].kind, CellKind::Blank);
        assert!(!t.viewport()[1].wrapped);
    }
    let mut t = Terminal::new(5, 2, 0).unwrap();
    t.feed("abcd界\x1b[H\x1b[44m\x1b[X".as_bytes());
    assert!(!t.viewport()[0].wrapped);
    assert_eq!(t.viewport()[0].cells[4], Cell::blank(Color::Indexed(4)));
    let mut t = Terminal::new(5, 1, 1).unwrap();
    t.feed("abcd界\r\x1b[P".as_bytes());
    assert_eq!(t.history()[0].cells[4].kind, CellKind::Blank);
}

#[test]
fn emoji_modifiers_need_a_display_base() {
    let mut t = Terminal::new(16, 2, 0).unwrap();
    t.feed("🏾a🏾☝🏾👩🏾🏾".as_bytes());
    let cells = &t.viewport()[0].cells;
    for (i, text) in [
        (0, "🏾"),
        (2, "a"),
        (3, "🏾"),
        (5, "☝🏾"),
        (6, "👩🏾"),
        (8, "🏾"),
    ] {
        assert_eq!(cells[i].text, text);
    }
    assert_eq!(t.cursor().x, 10);
}

#[test]
fn overwriting_wrapped_pairs_updates_previous_padding() {
    for text in ["\rX", "\rabc", "\x1b[2;2H!", "\x1b[2;2H語"] {
        let mut t = Terminal::new(5, 3, 0).unwrap();
        t.feed("\x1b[1mabcd界\x1b[0m".as_bytes());
        t.take_dirty_rows();
        t.feed(text.as_bytes());
        let spacer = &t.viewport()[0].cells[4];
        assert_eq!(spacer.kind, CellKind::Blank);
        assert_eq!(spacer.style.flags, 1);
        assert_eq!(t.take_dirty_rows(), vec![0, 1]);
    }
    let mut t = Terminal::new(5, 3, 0).unwrap();
    t.feed("abcde1界\x1b[1;5H文".as_bytes());
    assert_eq!(t.viewport()[0].cells[4].kind, CellKind::Blank);
    t.feed("\x1b[1;5H語".as_bytes());
    assert_eq!(t.viewport()[0].cells[4].kind, CellKind::Padding);
}

#[test]
fn unicode_17_display_widths() {
    let mut t = Terminal::new(8, 2, 0).unwrap();
    t.feed("\u{1faea}\u{1faef}\u{323b0}".as_bytes());
    assert_eq!(t.cursor().x, 6);
    for pair in t.viewport()[0].cells[..6].chunks_exact(2) {
        assert_eq!(pair[0].kind, CellKind::Wide);
        assert_eq!(pair[1].kind, CellKind::Tail);
    }
}

#[test]
fn host_input_modes_and_reset() {
    let mut t = Terminal::new(5, 2, 0).unwrap();
    assert_eq!(t.encode_focus(true), b"");
    assert_eq!(t.encode_paste(b"a\nb\t\x1b"), b"a\rb\t ");
    assert!(t.paste_needs_confirmation(b"a\rb"));
    assert!(!t.paste_needs_confirmation(b"ok"));
    t.feed(b"\x1b[?1004;2004h\x1b[>3u\x1b=");
    assert_eq!(t.encode_focus(true), b"\x1b[I");
    assert_eq!(t.encode_focus(false), b"\x1b[O");
    assert!(!t.paste_needs_confirmation(b"\na"));
    assert!(t.paste_needs_confirmation(b"x\x1b[201~"));
    assert_eq!(
        t.encode_paste(b"\n\x1b[201~"),
        b"\x1b[200~\n [201~\x1b[201~"
    );
    assert!(t.modes.contains(&66));
    t.feed(b"\x1b>\x1b[?1049h");
    assert!(!t.modes.contains(&66));
    assert!(t.alternate_scroll());
    assert_eq!(t.keyboard_flags(), 0);
    t.feed(b"\x1b[?1003h\x1b[?1006h");
    assert!(!t.alternate_scroll());
    t.feed(b"\x1b[?1003;1006l\x1b[?1049l");
    assert_eq!(t.keyboard_flags(), 3);
    t.feed(b"\x1b[>4;2m\x1bc");
    assert_eq!(t.encode_focus(false), b"");
    assert_eq!(t.encode_paste(b""), b"");
    assert!(!t.input.modify_other);
}

#[test]
fn pointer_formats_and_tracking() {
    use input::*;
    let mut t = Terminal::new(320, 12, 0).unwrap();
    t.resize_with_pixels(320, 12, 10, 20);
    let mut mouse = MouseEncoder::default();
    let mut e = MouseEvent {
        action: MouseAction::Press,
        button: Some(1),
        mods: SHIFT | CTRL | ALT,
        x: 15,
        y: 20,
        any_button_pressed: true,
    };
    assert!(mouse.encode(&t, e).is_empty());
    t.feed(b"\x1b[?9h");
    assert_eq!(mouse.encode(&t, e), b"\x1b[M \"\"");
    e.x = 3000;
    assert!(mouse.encode(&t, e).is_empty());
    t.feed(b"\x1b[?1000;1005h");
    assert_eq!(mouse.encode(&t, e), "\x1b[M<ō\"".as_bytes());
    e.action = MouseAction::Release;
    e.x = -10;
    t.feed(b"\x1b[?1015h");
    assert_eq!(mouse.encode(&t, e), b"\x1b[63;1;2M");
    t.feed(b"\x1b[?1002;1006h");
    assert_eq!(mouse.encode(&t, e), b"\x1b[<28;1;2m");
    e.action = MouseAction::Motion;
    assert!(mouse.encode(&t, e).is_empty());
    mouse.reset();
    assert_eq!(mouse.encode(&t, e), b"\x1b[<60;1;2M");
    e.any_button_pressed = false;
    assert!(mouse.encode(&t, e).is_empty());
    e.x = 15;
    t.feed(b"\x1b[?1003;1016h");
    for (button, code) in [
        (0, 63),
        (2, 62),
        (3, 61),
        (4, 124),
        (7, 127),
        (8, 188),
        (9, 189),
    ] {
        e.button = (button != 0).then_some(button);
        assert_eq!(
            mouse.encode(&t, e),
            format!("\x1b[<{code};15;20M").as_bytes()
        );
    }
    e.button = Some(10);
    assert!(mouse.encode(&t, e).is_empty());
}

#[test]
fn keyboard_legacy_and_keypad() {
    use input::*;
    let mut t = Terminal::new(8, 3, 0).unwrap();
    let send = |t: &Terminal, key, text, mods| {
        let mut e = KeyEvent::press(key, text);
        e.mods = mods;
        t.encode_key(e)
    };
    assert_eq!(send(&t, Key::A, "a", CTRL), b"\x01");
    assert_eq!(send(&t, Key::A, "A", SHIFT | CTRL), b"\x1b[97;6u");
    assert_eq!(send(&t, Key::A, "", ALT), b"\x1ba");
    assert_eq!(send(&t, Key::A, "a", ALT), b"\x1ba");
    assert_eq!(send(&t, Key::I, "i", CTRL), b"\x1b[105;5u");
    assert_eq!(send(&t, Key::TAB, "", SHIFT), b"\x1b[Z");
    assert_eq!(send(&t, Key::ARROW_UP, "", 0), b"\x1b[A");
    assert_eq!(send(&t, Key::ENTER, "", ALT), b"\x1b\r");
    assert_eq!(send(&t, Key::BACKSPACE, "", CTRL), b"\x08");
    t.feed(b"\x1b[?1;67h\x1b=");
    assert_eq!(send(&t, Key::BACKSPACE, "", 0), b"\x08");
    assert_eq!(send(&t, Key::BACKSPACE, "", ALT), b"\x1b\x7f");
    assert_eq!(send(&t, Key::ARROW_UP, "", 0), b"\x1bOA");
    assert_eq!(send(&t, Key::BACKSPACE, "", CTRL), b"\x7f");
    assert_eq!(send(&t, Key::NUMPAD_2, "", 0), b"2");
    t.feed(b"\x1b[?1035l");
    assert_eq!(send(&t, Key::NUMPAD_2, "", 0), b"\x1bOr");
    assert_eq!(send(&t, Key::NUMPAD_ENTER, "", CTRL), b"\x1bO5M");
    t.feed(b"\x1b[>4;2m");
    assert_eq!(send(&t, Key::A, "A", SHIFT), b"\x1b[27;2;65~");
    assert_eq!(send(&t, Key::A, "!", SHIFT), b"!");
    assert_eq!(send(&t, Key::ENTER, "", SHIFT), b"\x1b[27;2;13~");
    assert_eq!(send(&t, Key::BACKSPACE, "X", 0), b"");
    assert_eq!(send(&t, Key::ESCAPE, "e", 0), b"e");
    assert_eq!(send(&t, Key::ENTER, "文", 0), "文".as_bytes());
}

#[test]
fn kitty_alternates_text_and_key_lifecycle() {
    use input::*;
    let mut t = Terminal::new(8, 3, 0).unwrap();
    let mut e = KeyEvent::press(Key::A, "Ф");
    e.unshifted = Some('ф');
    e.mods = SHIFT;
    e.consumed = SHIFT;
    t.feed(b"\x1b[>1u");
    assert_eq!(t.encode_key(e), "Ф".as_bytes());
    t.feed(b"\x1b[>31u");
    assert_eq!(t.encode_key(e), b"\x1b[1092:1060:97;2;1060u");
    e.action = KeyAction::Repeat;
    assert_eq!(t.encode_key(e), b"\x1b[1092:1060:97;2:2;1060u");
    e.action = KeyAction::Release;
    assert_eq!(t.encode_key(e), b"\x1b[1092:1060:97;2:3u");
    e.mods = 0;
    e.text = "";
    assert_eq!(t.encode_key(e), b"\x1b[1092::97;1:3u");
    assert_eq!(
        t.encode_key(KeyEvent::press(Key::A, "e\u{301}")),
        b"\x1b[97;;101:769u"
    );
    assert_eq!(
        t.encode_key(KeyEvent::press(Key::ARROW_UP, "")),
        b"\x1b[1;1:1A"
    );
    assert!(
        t.encode_key(KeyEvent::press(Key::BACKSPACE, "ime"))
            .is_empty()
    );
    assert_eq!(t.encode_key(KeyEvent::press(Key::ENTER, "ok")), b"ok");
    t.feed(b"\x1b[<u");
    e.action = KeyAction::Press;
    e.composing = true;
    assert!(t.encode_key(e).is_empty());
    assert_eq!(
        t.encode_key(KeyEvent::press(Key::UNIDENTIFIED, "中文")),
        "中文".as_bytes()
    );
}

#[test]
fn physical_key_space_and_control_bytes() {
    use input::*;
    let mut t = Terminal::new(8, 3, 0).unwrap();
    for c in 32..=127u8 {
        let text = (c as char).to_string();
        let mut event = KeyEvent::press(Key::UNIDENTIFIED, &text);
        event.mods = CTRL;
        let result = t.encode_key(event);
        assert!(result.len() == 1 || result.ends_with(b"u"));
    }
    for seq in [b"\r".as_slice(), b"\x1b[>1u", b"\x1b[>31u"] {
        t.feed(seq);
        for i in 0..=175 {
            for mods in [0, CTRL, SHIFT | ALT, 63] {
                let mut event = KeyEvent::press(Key(i), "");
                event.mods = mods;
                for action in [KeyAction::Press, KeyAction::Release, KeyAction::Repeat] {
                    event.action = action;
                    let bytes = t.encode_key(event);
                    assert!(bytes.len() < 32);
                    if action == KeyAction::Release && t.keyboard_flags() != 31 {
                        assert!(bytes.is_empty());
                    }
                    if t.keyboard_flags() != 0 && bytes.len() > 1 {
                        assert!(bytes.starts_with(b"\x1b["));
                    }
                }
            }
        }
    }
}

#[test]
fn screen_modes_keep_separate_keyboard_stacks_and_cursors() {
    let mut t = Terminal::new(12, 4, 0).unwrap();
    t.feed(b"abc\x1b[>3u\x1b[?1048h\x1b[?47h\x1b[>8uZ\x1b[?47l!");
    assert_eq!(t.keyboard_flags(), 3);
    assert!(t.plain_text().starts_with("abc !"));
    assert!(t.resize(8, 3));
    t.feed(b"\x1b[?47h");
    assert_eq!(t.keyboard_flags(), 8);
    assert!(t.plain_text().starts_with("   Z"));
    t.feed(b"\x1b[?47l\x1b[?1048lX");
    assert!(t.plain_text().starts_with("abcX!"));
    t.feed(b"\x1b[?1047h\x1b[?1047l\x1b[?1047h");
    assert!(t.plain_text().trim().is_empty());
    t.feed(b"\x1b[?1047l\x1b[?1049htext\x1b[?1049h");
    assert!(t.plain_text().trim().is_empty());
    for _ in 0..10 {
        t.feed(b"\x1b[>1u");
    }
    t.feed(b"\x1b[<8u");
    assert_eq!(t.keyboard_flags(), 0);
}

#[test]
fn input_boundaries_and_mode_fallbacks() {
    use input::*;
    let mut t = Terminal::new(8, 6, 0).unwrap();
    let mut e = KeyEvent::press(Key::A, "A");
    e.mods = CTRL;
    assert_eq!(t.encode_key(e), b"\x01");
    e.mods |= SHIFT;
    e.text = "文";
    assert_eq!(t.encode_key(e), b"\x1b[25991;5u");
    t.feed(b"\x1b[>4;2m");
    e.mods = SHIFT;
    e.text = "!";
    assert_eq!(t.encode_key(e), b"!");
    t.feed(b"\x1b[2;3r\x1b[4;1H\x1b[5B");
    assert_eq!(t.cursor().y, 5);
    let mut t = Terminal::new(56000, 1, 0).unwrap();
    t.feed(b"\x1b[?1000;1005h");
    // A UTF-8 mouse coordinate cannot be a surrogate.
    let pointer = MouseEvent {
        action: MouseAction::Press,
        button: Some(1),
        mods: 0,
        x: 0xd800 - 33,
        y: 0,
        any_button_pressed: false,
    };
    assert!(MouseEncoder::default().encode(&t, pointer).is_empty());
}

#[test]
fn keyboard_lock_and_text_edge_cases() {
    use input::*;
    let mut t = Terminal::new(10, 4, 0).unwrap();
    let mut event = KeyEvent::press(Key::DIGIT_2, "@");
    event.mods = CTRL | SHIFT;
    assert_eq!(t.encode_key(event), b"\x1b[64;5u");
    event.text = "!";
    assert_eq!(t.encode_key(event), b"\x1b[33;5u");
    event.text = "A";
    event.mods = CTRL;
    event.unshifted = Some('文');
    assert_eq!(t.encode_key(event), b"\x1b[65;5u");
    t.feed(b"\x1b[?67h\x1b[>4;2m");
    assert_eq!(
        t.encode_key(KeyEvent::press(Key::UNIDENTIFIED, "e\u{301}")),
        "e\u{301}".as_bytes()
    );
    event = KeyEvent::press(Key::BACKSPACE, "");
    assert_eq!(t.encode_key(event), b"\x08");
    event.mods = CTRL;
    assert_eq!(t.encode_key(event), b"\x7f");
    event.mods = ALT;
    assert_eq!(t.encode_key(event), b"\x1b[27;3;127~");
    t.feed(b"\x1b[>2u");
    event.action = KeyAction::Release;
    assert!(t.encode_key(event).is_empty());
    t.feed(b"\x1b[>31u");
    event = KeyEvent::press(Key::SHIFT_LEFT, "");
    event.composing = true;
    assert_eq!(t.encode_key(event), b"\x1b[57441u");
    event = KeyEvent::press(Key::A, "a");
    event.mods = CAPS_LOCK | NUM_LOCK;
    assert_eq!(t.encode_key(event), b"\x1b[97;193;97u");
}

#[test]
fn editing_a_prefix_preserves_untouched_padding() {
    let mut t = Terminal::new(5, 2, 0).unwrap();
    t.feed("abcd界\x1b[1;2H\x1b[1K".as_bytes());
    assert_eq!(t.viewport()[0].cells[4].kind, CellKind::Padding);
    assert!(t.viewport()[0].wrapped);
    let mut row = Row::new(8, Color::Default);
    assert!(row.cells.wide(0, 'ᄀ', Style::plain()));
    assert!(!row.cells.wide(2, '가', Style::plain()));
}

#[test]
fn reset_releases_a_single_hold_with_backpressure() {
    let mut t = Terminal::new(8, 1, 0).unwrap();
    t.feed(b"\x1b[?2026l\x1b[?2026h\x1b[?2026h");
    t.feed(&[7; 254]);
    assert_eq!(t.feed(b"\x1bc"), 1);
    let events = t.take_events();
    assert_eq!(events.len(), 255);
    assert_eq!(events[0], Event::SynchronizedOutput(true));
    assert_eq!(t.feed(b"c"), 1);
    assert_eq!(
        t.take_events(),
        vec![Event::SynchronizedOutput(false), Event::Reset]
    );
}

#[test]
fn selection_ignores_trailing_blank_rows_and_loses_an_erased_end() {
    let mut t = Terminal::new(5, 3, 0).unwrap();
    t.feed(b"  x");
    let first = t.select_all().unwrap();
    assert_eq!(first.start, first.end);
    assert_eq!(t.select_line(first.start), Some(first));
    t.feed(b"yz");
    let range = t.select_all().unwrap();
    assert_eq!(t.extract(range).unwrap(), "xyz");
    assert!(t.set_selection(Some(range)));
    t.feed(b"\x1b[5G\x1b[X");
    assert_eq!(t.selection(), None);
    assert_eq!(t.extract(t.select_all().unwrap()).unwrap(), "xy");
}

#[test]
fn select_trimmed_history_and_wrapped_lines() {
    let mut t = Terminal::new(4, 2, 10).unwrap();
    let point = TextPoint { row: 1, column: 3 };
    t.feed(b"   ");
    assert_eq!(t.select_all(), None);
    assert_eq!(t.select_line(point), None);
    t.feed("界e\u{301} \r\n x  ".as_bytes());
    assert_eq!(t.history().len(), 1);
    let all = t.select_all().unwrap();
    assert_eq!(t.extract(all).unwrap(), "界e\u{301}\n x");
    let line = t.select_line(point).unwrap();
    assert_eq!(line.start, TextPoint { row: 1, column: 0 });
    assert_eq!(t.extract(line).unwrap(), "界e\u{301}");
    assert_eq!(t.select_line(TextPoint { row: 0, column: 0 }), Some(line));
    assert_eq!(t.select_line(TextPoint { row: 3, column: 0 }), None);
    assert_eq!(t.select_line(TextPoint { row: 1, column: 4 }), None);
    t.feed(b"\x1b[?1049h");
    assert_eq!(t.select_all(), None);
}

#[test]
fn select_and_search_across_history_and_soft_wraps() {
    let mut t = Terminal::new(4, 2, 10).unwrap();
    t.feed("abc界e\u{301}f\r\nabc \r\nz".as_bytes());
    assert_eq!(t.logical_text(), "abc界e\u{301}f\nabc\nz");
    let hit = t.search("c界", 1)[0];
    assert_eq!(t.extract(hit).unwrap(), "c界");
    assert_eq!(
        t.extract(Selection {
            start: hit.end,
            end: hit.start,
            ..hit
        })
        .unwrap(),
        "c界"
    );
    assert_eq!(t.extract(t.search("\u{301}", 1)[0]).unwrap(), "e\u{301}");
    assert_eq!(t.search("abc", 10).len(), 2);
    assert!(t.search("fabc", 2).is_empty());
    assert!(t.search("", 2).is_empty());
    assert!(t.search("abc", 0).is_empty());
    let mut rect = Selection {
        start: TextPoint { row: 2, column: 2 },
        end: TextPoint { row: 1, column: 1 },
        rectangular: true,
    };
    assert_eq!(t.extract(rect).unwrap(), "界e\u{301}\nbc");
    rect.start.column = 4;
    assert_eq!(t.extract(rect), None);
    rect.start.row = usize::MAX;
    assert_eq!(t.extract(rect), None);
    assert!(t.resize(7, 3));
    assert_eq!(t.extract(t.search("bc界", 2)[0]).unwrap(), "bc界");
    t.feed(b"\x1b[?1049h");
    assert!(t.search("abc", 10).is_empty());
}

#[test]
fn clipboard_requires_host_approval_and_preserves_the_request_terminator() {
    let mut t = Terminal::new(4, 2, 0).unwrap();
    for byte in b"\x1b]52;;?\x07\x1b]52;p;?\x1b\\" {
        t.feed(&[*byte]);
    }
    let requests = t.take_events();
    assert_eq!(requests.len(), 2);
    for (i, event) in requests.iter().enumerate() {
        let Event::Clipboard(Clipboard::Read(q)) = event else {
            panic!()
        };
        assert_eq!(q.targets(), ["c", "p"][i]);
        for data in [&b""[..], b"a", b"hi", b"\xff\0\x07", "文字🙂".as_bytes()] {
            let bytes = q.reply(data);
            assert!(bytes.ends_with(if i == 0 { b"\x07" } else { b"\x1b\\" }));
            if data == b"hi" {
                assert_eq!(&bytes[7..11], b"aGk=");
            }
            t.feed(&bytes);
            assert_eq!(
                t.take_events(),
                vec![Event::Clipboard(Clipboard::Write {
                    targets: q.targets().to_string(),
                    data: data.to_vec()
                })]
            );
        }
    }
    for payload in ["c", "cp;?", "c;A", "p;abc==", "c;A===", "c;aG!=", "c;AB=="] {
        t.feed(format!("\x1b]52;{payload}\x07").as_bytes());
    }
    assert!(t.take_events().is_empty());
    t.feed(b"\x1b]52;s;aGk\x07");
    assert_eq!(
        t.take_events(),
        vec![Event::Clipboard(Clipboard::Write {
            targets: "s".to_string(),
            data: b"hi".to_vec()
        })]
    );
}

#[test]
fn links_survive_reflow_and_clear_on_overwrite() {
    let mut t = Terminal::new(6, 2, 5).unwrap();
    let data = "\x1b]8;foo:id=x;https://a;b\x1b\\a界❤️\x1b]8;;\x07z";
    for byte in data.bytes() {
        t.feed(&[byte]);
    }
    assert!(t.resize(4, 3));
    let mut linked = 0;
    for row in t.viewport() {
        for cell in &row.cells {
            if let Some(link) = &cell.annotation.link {
                assert_eq!(link.uri, "https://a;b");
                assert_eq!(link.id.as_deref(), Some("x"));
                linked += 1;
            }
        }
    }
    assert_eq!(linked, 5);
    t.feed(b"\x1b[H!\x1b]8;bad\x07");
    assert!(t.viewport()[0].cells[0].annotation.link.is_none());
    t.feed(b"\x1b[2J");
    assert!(
        t.viewport()
            .iter()
            .all(|r| r.cells.iter().all(|c| c.annotation.link.is_none()))
    );
}

#[test]
fn prompt_regions_follow_shell_markers_and_screen_switches() {
    let mut t = Terminal::new(10, 4, 0).unwrap();
    assert!(!t.cursor_at_prompt());
    t.feed(b"prev\x1b]133;A\x07$\x1b]133;B\x07ls");
    assert_eq!(t.cursor.y, 1);
    assert_eq!(t.semantic(), Semantic::Input);
    assert_eq!(
        t.viewport()[1].cells[0].annotation.semantic,
        Semantic::Prompt
    );
    assert!(t.cursor_at_prompt());
    t.feed(b"\x1b[?1049h");
    assert!(!t.cursor_at_prompt());
    t.feed(b"\x1b[?1049l\x1b]133;C\x07");
    assert!(t.cursor_at_prompt());
    t.feed(b"\r\nout\x1b]133;D;0\x07");
    assert!(!t.cursor_at_prompt());
    t.feed(b"\x1b]133;L\x07\x1b]133;I\x07x\n");
    assert_eq!(t.semantic(), Semantic::Output);
}

#[test]
fn ansi_insert_newlines_and_saved_dec_modes() {
    let mut t = Terminal::new(8, 3, 0).unwrap();
    t.feed(b"abc\x1b[2G\x1b[4;20hX\nY\x1b[4;20l");
    assert_eq!(t.plain_text(), "aXbc\nY\n");
    t.feed("界\x1b[3G\x1b[4h界".as_bytes());
    assert_eq!(t.viewport()[1].cells[1].kind, CellKind::Blank);
    t.feed(b"\x1b[8Gz\x1b[?3h\x1b[?1;7;2033h\x1b[?1;7;9999;xs");
    assert_eq!(t.mode_enabled(true, 3), Some(false));
    assert_eq!(t.mode_enabled(false, 4), Some(true));
    assert_eq!(t.mode_enabled(true, 7), Some(true));
    assert_eq!(t.mode_enabled(true, 9999), None);
    assert_eq!(
        t.take_events(),
        vec![Event::PtyWrite(b"\x1b[?999;1n".to_vec())]
    );
    t.feed(b"\x1b[?1;7;9999;s\x1b[?1;7s\x1b[?1;7l\x1b[?1;7r");
    assert_eq!(t.mode_enabled(true, 1), Some(true));
    assert!(t.autowrap);
    t.feed(b"\x1b[?25l\x1b[?25r");
    assert!(t.cursor.visible);
}

#[test]
fn custom_tabs_and_reverse_wrap() {
    let mut t = Terminal::new(10, 3, 0).unwrap();
    t.feed(b"\x1b[3g\x1b[4G\x1bH\r\t");
    assert_eq!(t.cursor.x, 3);
    t.feed(b"\x1b[g\r\x1b[I");
    assert_eq!(t.cursor.x, 9);
    t.feed(b"\x1b[Z\x1b[?45h\x08");
    assert_eq!(t.cursor.x, 0);
    t.feed(b"1234567890\x08");
    assert_eq!(t.cursor.x, 9);
    t.feed(b"ab\x1b[2D");
    assert_eq!((t.cursor.x, t.cursor.y), (9, 0));
    t.feed(b"\x1b[3;1H\x08");
    assert_eq!(t.cursor.y, 2);
    t.feed(b"\x1b[?1045h\x1b[H\x08");
    assert_eq!((t.cursor.x, t.cursor.y), (9, 2));
}

#[test]
fn late_width_change_at_the_margin_preserves_the_entire_cluster() {
    for cols in 1..=4 {
        let mut t = Terminal::new(cols, 1, 2).unwrap();
        t.feed(&vec![b'x'; cols as usize - 1]);
        t.feed("❤".as_bytes());
        t.feed("\u{fe0f}".as_bytes());
        if cols == 1 {
            assert_eq!(t.plain_text(), "❤");
        } else {
            assert_eq!(t.plain_text(), "❤️");
            assert_eq!(
                t.history()[0].cells[cols as usize - 1].kind,
                CellKind::Padding
            );
            assert_eq!(t.cursor.pending, cols == 2);
        }
    }
}

#[test]
fn complete_csi_matches_bytewise_controls_and_event_pressure() {
    let mut data = vec![7; 225];
    data.extend_from_slice(b"\x1b[?2033h\x1b[?2033$p\x1b[?1;25s");
    let mut a = Terminal::new(10, 2, 0).unwrap();
    let mut b = Terminal::new(10, 2, 0).unwrap();
    let mut full = Terminal::new(10, 2, 0).unwrap();
    assert_eq!(full.feed(&data), 232);
    for piece in [
        &data[..232],
        &data[232..],
        b"\x1b[38;2;21;22;23mx\x1b[1\x07;3Hz\x1b[4mA\x1b[0m",
    ] {
        assert_eq!(a.feed(piece), piece.len());
        for byte in piece {
            b.feed(&[*byte]);
        }
        assert_eq!(a.take_events(), b.take_events());
        assert_eq!(a, b);
    }
}

#[test]
fn overlapping_search_matches_ascii_case_and_hard_breaks() {
    let mut t = Terminal::new(6, 2, 10).unwrap();
    t.feed(b"Aaaa  \r\nB");
    assert_eq!(t.search("aa", 9).len(), 3);
    assert_eq!(t.search("aa", 2).len(), 2);
    let hit = t.search("a\nb", 1)[0];
    assert_eq!(t.extract(hit).unwrap(), "a\nB");
    assert!(t.search("xyz123456", 1).is_empty());
    assert!(t.search("aaab", 1).is_empty());
}

#[test]
fn paste_event_mode_requires_an_opted_in_host() {
    let mut t = Terminal::new(4, 2, 0).unwrap();
    t.feed(b"\x1b[?5522h\x1b[?5522$p");
    assert_eq!(
        t.take_events(),
        vec![Event::PtyWrite(b"\x1b[?5522;0$y".to_vec())]
    );
    assert_eq!(t.mode_enabled(true, 5522), None);
    t.set_clipboard_host(true);
    t.feed(b"\x1b[?5522h\x1b[?5522s");
    assert_eq!(t.mode_enabled(true, 5522), Some(true));
    t.set_clipboard_host(false);
    t.set_clipboard_host(true);
    t.feed(b"\x1b[?5522r\x1bc");
    assert_eq!(t.mode_enabled(true, 5522), Some(false));
}

#[test]
fn snapshot_at_every_byte_keeps_partial_parser_and_pending_events() {
    let data = concat!(
        "\x1b]2;test\x07\x1b]7;file:///tmp\x07\x1b]9;4;1;25\x07\x07",
        "\x1b]7501;state=working:id=build\x1b\\\x1b]52;p;?\x1b\\\x1b]52;c;aGk=\x07",
        "\x1b[?2026h\x1b[?2048h\x1b[?1;25s\x1b[?1002;1006h\x1b[>4;2m",
        "\x1b[>31u\x1b[38;2;5;6;7;48;5;9;4:3mhello界",
        "\x1b]8;id=1;https://example.org\x1b\\link👩🏾‍💻\x1b]8;;\x07",
        "\x1b]133;A\x07$\x1b]133;B\x07ls\x1b]133;C\x07\r\n",
        "\x1b7\x1b[?1049h\x1b[>8u\x1b[?u\x1b[6n\x1b[?1049l\x1b8",
        "\x1bP$qm\x1b\\\x1b_opaque\x1b\\\x1b(B\x1b[?2026l\x1bcOK"
    )
    .as_bytes();
    let mut original = Terminal::with_ghostty_history(9, 3, 5).unwrap();
    original.set_clipboard_host(true);
    original.set_padded_queries(true);
    assert!(original.resize_with_pixels(9, 3, 8, 16));
    original.take_dirty_rows();
    let mut image = original.snapshot().unwrap();
    for &byte in data {
        let mut restored = Terminal::restore(&image).unwrap();
        assert_eq!(image, restored.snapshot().unwrap());
        assert_eq!(original.feed(&[byte]), 1);
        assert_eq!(restored.feed(&[byte]), 1);
        image = original.snapshot().unwrap();
        assert_eq!(image, restored.snapshot().unwrap());
    }
    let mut restored = Terminal::restore(&image).unwrap();
    assert_eq!(original.take_events(), restored.take_events());
    assert!(restored.take_events().is_empty());
    assert_eq!(original, restored);
}

#[test]
fn snapshot_preserves_history_policy_screen_and_full_queue() {
    let mut t = Terminal::with_history_pages(4, 2, 4, 2).unwrap();
    t.feed("a界b界e\u{301}\r\nbb\r\ncc\r\ndd\r\nee\r\nff".as_bytes());
    t.feed(b"\x1b[?47hALT\x1b[?47l\x1b[?6h\x1b[?1;7s");
    assert_eq!(t.feed(&[7; 257]), 256);
    let mut copy = Terminal::restore(&t.snapshot().unwrap()).unwrap();
    assert_eq!(copy.feed(b"A"), 0);
    assert_eq!(copy.take_events(), t.take_events());
    for cols in [7, 3, 6, 2, 4] {
        for v in [&mut t, &mut copy] {
            assert!(v.resize(cols, 3));
            v.feed(b"\x1b[?47h\x1b[6n\x1b[?47l\x1b[?1;7rnext\r\n");
        }
        assert_eq!(copy.snapshot().unwrap(), t.snapshot().unwrap());
    }
}

#[test]
fn snapshot_rejects_corruption_and_inconsistent_state() {
    let mut t = Terminal::new(4, 2, 2).unwrap();
    t.feed(
        "界\u{301}x\r\ny\x1b[?1s\x1b]52;c;?\x07\x1b[?1049h\x1b]8;;uri\x07abc\x1b]133;A\x07"
            .as_bytes(),
    );
    t.feed(&[0xf0]);
    let image = t.snapshot().unwrap();
    for n in 0..image.len() {
        assert!(Terminal::restore(&image[..n]).is_err());
    }
    let mut damaged = image.clone();
    damaged[8] = 99;
    assert_eq!(
        Terminal::restore(&damaged),
        Err(SnapshotError::UnsupportedVersion)
    );
    damaged = image.clone();
    damaged[12] ^= 1;
    assert_eq!(Terminal::restore(&damaged), Err(SnapshotError::Invalid));
    let mut invalid = Terminal::new(4, 2, 0).unwrap();
    invalid.keys.clear();
    assert!(Terminal::restore(&invalid.snapshot().unwrap()).is_err());
    invalid.keys.push(0);
    invalid.grid[0].cells[3].kind = CellKind::Wide;
    invalid.grid[0].cells[3].text = "界".to_string();
    assert!(Terminal::restore(&invalid.snapshot().unwrap()).is_err());
}

#[test]
fn snapshot_validates_the_inner_format_independently_of_checksum() {
    fn signed(payload: &[u8]) -> Vec<u8> {
        let mut image = payload.to_vec();
        image.extend_from_slice(&snapshot::checksum(payload).to_le_bytes());
        image
    }
    let mut t = Terminal::new(4, 2, 2).unwrap();
    t.resize_with_pixels(4, 2, 10, 21);
    t.set_clipboard_host(true);
    t.feed(
        concat!(
            "\x1bc\x07\x1b[?1;7;5522s\x1b[?2026h\x1b[?2048h\x1b]2;t\x07\x1b]7;pwd\x07",
            "\x1b]133;A\x07\x1b]9;4;1;3\x07\x1b]7501;?\x07\x1b]52;c;?\x07\x1b]52;s;YQ==\x07",
            "\x1b]8;id=k;target\x07\x1b[38;2;1;2;3;48;5;4mabc界\x1b]8;;\x07\r\n",
            "\x1b[?1049h界\x1b]8;;target\x07ab"
        )
        .as_bytes(),
    );
    t.feed(&[0xf0]);
    let image = t.snapshot().unwrap();
    assert_eq!(
        Terminal::restore(&image).unwrap().snapshot().unwrap(),
        image
    );
    let body = &image[..image.len() - 8];
    for n in 10..body.len() {
        assert!(Terminal::restore(&signed(&body[..n])).is_err());
        let mut bytes = body.to_vec();
        for v in [0, 1, 2, 255] {
            bytes[n] = v;
            if let Ok(restored) = Terminal::restore(&signed(&bytes)) {
                assert_eq!(restored.snapshot().unwrap(), signed(&bytes));
            }
        }
    }
    let mut extra = body.to_vec();
    extra.push(0);
    assert!(Terminal::restore(&signed(&extra)).is_err());
    assert_eq!(t.snapshot_with_limit(1), Err(SnapshotError::TooLarge));
    assert_eq!(
        t.snapshot_with_limit(image.len() - 1),
        Err(SnapshotError::TooLarge)
    );
    assert_eq!(
        Terminal::restore_with_limit(&image, 128),
        Err(SnapshotError::TooLarge)
    );
    let mut compact = Terminal::new(5, 1, 0).unwrap();
    assert_eq!(compact.snapshot_with_limit(1), Err(SnapshotError::TooLarge));
    compact.feed(b"\x1b[31mred");
    compact.grid[0].cells.storage.codes[0] = 0xffffffff;
    assert!(Terminal::restore(&compact.snapshot().unwrap()).is_err());
    let mut active = Terminal::new(1, 1, 0).unwrap();
    active.feed(b"\x1b[?47h");
    let active = active.snapshot().unwrap();
    // Both blank screens have identical encodings. Omit the second
    // one while leaving the alternate screen active.
    let mut no_primary = active[..active.len() - 8].to_vec();
    let len = no_primary.len();
    let size = (1..len / 2)
        .rev()
        .find(|&n| {
            no_primary[len - n - 1] == 1
                && no_primary[len - n..] == no_primary[len - 2 * n - 1..len - n - 1]
        })
        .unwrap();
    no_primary.truncate(len - size);
    *no_primary.last_mut().unwrap() = 0;
    assert!(Terminal::restore(&signed(&no_primary)).is_err());
}

#[test]
fn snapshot_validates_cell_shapes_and_keyboard_limits() {
    let mut t = Terminal::new(4, 1, 0).unwrap();
    t.feed(b"\x1b[>4;2m");
    let mut e = input::KeyEvent::press(input::Key::DIGIT_1, "!");
    e.mods = input::SHIFT;
    assert_eq!(t.encode_key(e), b"!");
    t.grid[0].cells[0].text.clear();
    assert_eq!(t.snapshot_with_limit(1), Err(SnapshotError::TooLarge));
    assert!(Terminal::restore(&t.snapshot().unwrap()).is_err());
    t.grid[0].cells[0].text.push('x');
    assert!(Terminal::restore(&t.snapshot().unwrap()).is_err());
    t.grid[0].cells[0].kind = CellKind::Tail;
    assert!(Terminal::restore(&t.snapshot().unwrap()).is_err());
    t.grid[0].cells.reset(Color::Default);
    for code in [0x800000, 0x110000, 0x200000, 0x400000, 0x00600000] {
        t.grid[0].cells.storage.codes[0] = code;
        assert!(Terminal::restore(&t.snapshot().unwrap()).is_err());
    }
    t.grid[0].cells.storage.codes[0] = 0;
    t.keys[0] = 32;
    assert!(Terminal::restore(&t.snapshot().unwrap()).is_err());
}

#[test]
fn tracked_endpoints_survive_editing_scrolling_reflow_and_restore() {
    let mut t = Terminal::new(6, 2, 4).unwrap();
    t.feed("ab界cd123".as_bytes());
    let hit = t.search("界cd1", 1)[0];
    assert!(t.set_selection(Some(hit)));
    assert!(!t.set_selection(Some(Selection {
        end: TextPoint { row: 99, column: 0 },
        ..hit
    })));
    assert_eq!(t.selection(), Some(hit));
    t.feed(b"\r\nnext");
    assert_eq!(t.extract(t.selection().unwrap()).unwrap(), "界cd1");
    t.resize(5, 3);
    let mut t = Terminal::restore(&t.snapshot().unwrap()).unwrap();
    assert_eq!(t.extract(t.selection().unwrap()).unwrap(), "界cd1");
    t.feed(b"\x1b[?1049h");
    assert!(t.selection().is_none());
    t.feed(b"\x1b[?1049l");
    assert!(t.selection().is_some());
    t.feed(b"\r\nx\r\nx\r\nx\r\nx\r\nx\r\nx\r\nx");
    assert_eq!(t.selection(), None);
    t.feed("\x1b[H界".as_bytes());
    let point = TextPoint {
        row: t.history.len(),
        column: 1,
    };
    assert!(t.set_selection(Some(Selection {
        start: point,
        end: point,
        rectangular: true
    })));
    assert_eq!(t.extract(t.selection().unwrap()).unwrap(), "界");
    assert!(t.selection().unwrap().rectangular);
    t.feed(b"\r\x1b[@");
    assert_eq!(t.selection().unwrap().start.column, 1);
    t.feed(b"\x1b[2G!");
    assert!(t.selection().is_none());
    assert!(t.set_selection(None));
}

#[test]
fn incremental_search_stays_bounded_across_empty_lines_and_history() {
    let mut t = Terminal::new(4, 2, 20).unwrap();
    t.feed("aaa界zzz\r\n\r\n界ZZZ\r\nZ".as_bytes());
    for needle in ["a界z", "界zzz", "\n\n", "Z\nZ", "aa", "z", ""] {
        let full = t.search(needle, 20);
        let mut scan = t.start_search(needle, 20);
        assert!(scan.advance(0).is_empty());
        let mut hits = Vec::new();
        while !scan.finished() {
            hits.extend(scan.advance(1));
        }
        assert_eq!(full, hits);
        assert!(scan.advance(20).is_empty());
    }
    let hit = t.search("a界z", 1)[0];
    assert!(t.set_selection(Some(hit)));
    assert_eq!(t.selection(), Some(hit));
}

#[test]
fn horizontal_margins_preserve_neighbors_and_report_relative_positions() {
    let mut t = Terminal::new(10, 3, 4).unwrap();
    t.feed(b"aaaaaaaaaa\r\nbbbbbbbbbb\r\ncccccccccc");
    t.feed(b"\x1b[?69h\x1b[3;7s\x1b[9;2s\x1bP$qs\x1b\\\x1b[?6h\x1b[2;4H\x1b[6n");
    assert_eq!(
        t.take_events(),
        vec![
            Event::PtyWrite(b"\x1bP1$r3;7s\x1b\\".to_vec()),
            Event::PtyWrite(b"\x1b[2;4R".to_vec()),
        ]
    );
    let mut t = Terminal::restore(&t.snapshot().unwrap()).unwrap();
    t.feed(b"\x1b[L");
    assert_eq!(t.plain_text(), "aaaaaaaaaa\nbb     bbb\nccbbbbbccc");
    t.feed(b"\x1b[3;1H\n");
    assert_eq!(t.plain_text(), "aa     aaa\nbbbbbbbbbb\ncc     ccc");
    assert!(t.history().is_empty());
    t.feed(b"\x1b[?6l\x1b[H\r\x1b[2P\x1b[10G\x1b[2@X");
    assert!(t.plain_text().starts_with("aa     aaX"));
    t.feed(b"\x1b[?6h\t\x1b[Z\x1bE");
    assert_eq!((t.cursor.x, t.cursor.y), (2, 1));
    t.feed(b"\x1b[?69l");
    assert!(!t.partial_width());
    t.feed(b"\x1b[?69h\x1b[3;7s\x1b[s\x1b[2;s");
    assert!(t.resize(7, 4));
    assert!(!t.partial_width());
}

#[test]
fn horizontal_margins_wrap_wide_and_joined_glyphs() {
    for glyph in ["界", "❤️"] {
        let mut t = Terminal::new(10, 3, 2).unwrap();
        t.feed(b"\x1b[?69h\x1b[3;7s\x1b[7G");
        t.feed(glyph.as_bytes());
        assert_eq!((t.cursor.x, t.cursor.y), (4, 1));
        assert!(!t.grid[0].wrapped);
        assert_eq!(t.grid[1].cells[2].text, glyph);
        t.feed(b"\x1b[6G");
        t.feed(glyph.as_bytes());
        assert!(t.cursor.pending);
        t.feed(b"\x1b[?69lZ");
        assert_eq!((t.cursor.x, t.cursor.y), (1, 2));
    }
}

#[test]
fn kitty_clipboard_packets_require_a_host_and_survive_checkpoints() {
    let read = b"\x1b]5522;type=read:loc=primary:id=x*;dGV4dC9wbGFpbg==\x1b\\";
    let mut t = Terminal::new(5, 1, 0).unwrap();
    t.feed(read);
    assert!(t.take_events().is_empty());
    t.set_clipboard_host(true);
    for b in read {
        t.feed(&[*b]);
        t = Terminal::restore(&t.snapshot().unwrap()).unwrap();
    }
    let Event::KittyClipboard(q) = t.take_events().pop().unwrap() else {
        panic!()
    };
    assert!(q.primary);
    assert_eq!(q.id(), "x");
    assert!(q.read_reply("other", b"").is_none() && q.write_reply(true).is_none());
    assert_eq!(q.read_reply("text/plain",b"Ghostty").unwrap(),b"\x1b]5522;type=read:status=OK:loc=primary:id=x\x1b\\\x1b]5522;type=read:status=DATA:id=x:mime=dGV4dC9wbGFpbg==;R2hvc3R0eQ==\x1b\\\x1b]5522;type=read:status=DONE:id=x\x1b\\");
    t.feed(b"\x1b]5522;type=write:id=42:other=a\x07\x1b]5522;type=wdata:mime=dGV4dC9wbGFpbg==;YQ==\x07\x1b]5522;type=wdata\x07");
    let mut events = Terminal::restore(&t.snapshot().unwrap())
        .unwrap()
        .take_events()
        .into_iter();
    let Some(Event::KittyClipboard(q)) = events.next() else {
        panic!()
    };
    assert!(q.read_reply("", b"").is_none());
    assert_eq!(
        q.write_reply(false).unwrap(),
        b"\x1b]5522;type=write:status=EPERM:id=42\x07"
    );
    assert_eq!(
        q.write_reply(true).unwrap(),
        b"\x1b]5522;type=write:status=DONE:id=42\x07"
    );
    let Some(Event::KittyClipboard(q)) = events.next() else {
        panic!()
    };
    assert_eq!(
        q.operation,
        KittyOperation::Data {
            mime: "text/plain".into(),
            base64: "YQ==".into()
        }
    );
    assert!(
        matches!(events.next(),Some(Event::KittyClipboard(q)) if q.operation==KittyOperation::Commit)
    );
    t.take_events();
    for data in [
        "type=wdata:mime=a",
        "type=wdata:mime=YQ==;!",
        "type=walias",
        &"x".repeat(4092),
    ] {
        t.feed(format!("\x1b]5522;{data}\x07").as_bytes());
        assert!(
            matches!(t.take_events().pop(),Some(Event::KittyClipboard(q)) if q.operation==KittyOperation::Abort)
        );
    }
    t.feed(b"\x1b]5522;type=unknown\x07\x1b]5522;type=read;!\x07");
    assert!(t.take_events().is_empty());
}

#[test]
fn graphics_packets_are_bounded_opaque_and_opt_in() {
    let bytes = b"\x1b_Ga=T,f=24;AQID\x1b\\\x1bP0;1;2q#0~\x1b\\!";
    let mut t = Terminal::new(4, 1, 0).unwrap();
    t.feed(bytes);
    assert!(t.take_events().is_empty());
    t.set_graphics_host(true);
    t.feed(b"\x1bc");
    t.take_events();
    for b in bytes {
        t.feed(&[*b]);
        t = Terminal::restore(&t.snapshot().unwrap()).unwrap();
    }
    assert_eq!(
        t.take_events(),
        vec![
            Event::Graphics(Graphics::Kitty(b"Ga=T,f=24;AQID".to_vec())),
            Event::Graphics(Graphics::Sixel(b"0;1;2q#0~".to_vec()))
        ]
    );
    assert_eq!(t.plain_text(), "!");
    t.feed(b"\x1b_G");
    t.feed(&[b'X'; 4096]);
    t.feed(b"\x1b\\\x1b_ignored\x1b\\\x1b_G\x1b]2;hidden\x07\x1b\\\x1bPq\x1b\x1b\\\x1b_G\x18");
    let mut t = Terminal::restore(&t.snapshot().unwrap()).unwrap();
    assert_eq!(t.take_events(), vec![Event::Graphics(Graphics::Overflow)]);
    t.feed(b"\x1b_Ga=q\x1b");
    t.set_graphics_host(false);
    t.feed(b"\\");
    assert!(t.take_events().is_empty());
}

#[test]
fn column_switching_requires_permission_and_reverse_video_repaints() {
    let mut t = Terminal::new(8, 2, 2).unwrap();
    t.resize_with_pixels(8, 2, 10, 20);
    t.feed(b"text\x1b[?3h");
    assert_eq!(t.dimensions(), (8, 2));
    t.feed(b"\x1b[?40;3h");
    assert_eq!(t.dimensions(), (132, 2));
    let mut t = Terminal::restore(&t.snapshot().unwrap()).unwrap();
    t.feed(b"\x1b[18t");
    assert_eq!(
        t.take_events(),
        vec![Event::PtyWrite(b"\x1b[8;2;8t".to_vec())]
    );
    assert_eq!(t.mode_enabled(true, 3), Some(true));
    assert_eq!(t.plain_text(), "\n");
    t.feed(b"next\x1b[?3l!");
    assert_eq!(t.dimensions(), (80, 2));
    assert_eq!(t.plain_text(), "!\n");
    t.take_dirty_rows();
    t.feed(b"\x1b[?5h");
    assert_eq!(t.take_dirty_rows(), vec![0, 1]);
    t.feed(b"\x1b[?5h");
    assert!(t.take_dirty_rows().is_empty());
    t.feed(b"\x1b[?5l");
    assert_eq!(t.take_dirty_rows(), vec![0, 1]);
    let mut limited = Terminal::new(2, 1, 10000).unwrap();
    limited.feed(b"\x1b[?40;3h");
    assert_eq!(limited.dimensions(), (2, 1));
    assert_eq!(limited.mode_enabled(true, 3), Some(false));
}

#[test]
fn bulk_scrolling_matches_streaming_across_controls_and_expanded_rows() {
    for cols in [1, 2, 5, 8, 96] {
        for rows in [1, 2, 4] {
            let mut t = Terminal::new(cols, rows, 0).unwrap();
            t.feed("界e\u{301}\x1b[41m!\x1b[0m".as_bytes());
            t.take_dirty_rows();
            let mut split = Terminal::restore(&t.snapshot().unwrap()).unwrap();
            let input =
                b"abcdefg\r\nhijklmn\r\nopqrs\r\n0123456789\x1b[6n\r\n\r\nabcd\r\n".repeat(12);
            t.feed(&input);
            for b in input {
                split.feed(&[b]);
            }
            assert_eq!(t.snapshot().unwrap(), split.snapshot().unwrap());
        }
    }
}

#[test]
fn snapshot_checks_mode_and_parser_consistency() {
    let mut t = Terminal::new(8, 1, 0).unwrap();
    t.left_margin = 1;
    assert!(Terminal::restore(&t.snapshot().unwrap()).is_err());
    t.left_margin = 0;
    t.pen.annotation.anchor = 1;
    assert!(Terminal::restore(&t.snapshot().unwrap()).is_err());
    t.pen.annotation.anchor = 0;
    for state in [parser::State::KittyEsc, parser::State::SixelEsc] {
        t.parser.state = state;
        assert!(Terminal::restore(&t.snapshot().unwrap()).is_err());
    }
}

#[test]
fn clipboard_transactions_are_atomic_bounded_and_support_aliases() {
    use clipboard::{Action, Transactions};
    fn packet(s: &str) -> KittyClipboard {
        KittyClipboard::parse(s.as_bytes(), Terminator::Bel).unwrap()
    }
    let mut tx = Transactions::new(8);
    assert_eq!(
        packet("type=walias:mime=???;YQ==").operation,
        KittyOperation::Abort
    );
    assert!(packet("type=read;YQ==").read_contents(&[]).is_some());
    assert_eq!(
        packet("type=walias:mime=;YQ==").operation,
        KittyOperation::Abort
    );
    let begin = || packet("type=write:id=7");
    let end = || packet("type=wdata");
    assert!(tx.accept(end()).is_none());
    tx.accept(begin());
    tx.accept(packet("type=wdata:mime=YQ==;Y"));
    tx.accept(packet("type=wdata:mime=YQ==;Q==Yg=="));
    tx.accept(packet("type=wdata:mime=Yg==;Yw=="));
    tx.accept(packet("type=walias:mime=YQ==;YiBj"));
    tx.accept(packet("type=walias:mime=Yw==;ZA=="));
    tx.accept(packet("type=walias:mime=YQ==;Yg=="));
    tx.accept(packet("type=walias:mime=eg==;eA=="));
    let Some(Action::Write(request, contents)) = tx.accept(end()) else {
        panic!()
    };
    assert_eq!(request.id(), "7");
    assert_eq!(contents.len(), 4);
    assert!(contents.iter().all(|v| v.bytes.as_slice() == b"ab"));
    let Some(Action::Read(q)) = tx.accept(packet("type=read;LiBhIGI=")) else {
        panic!()
    };
    assert!(request.read_contents(&contents).is_none());
    assert_eq!(q.read_contents(&contents).unwrap(),b"\x1b]5522;type=read:status=OK\x07\x1b]5522;type=read:status=DATA:mime=Lg==;YSBiIGMgZAo=\x07\x1b]5522;type=read:status=DATA:mime=YQ==;YWI=\x07\x1b]5522;type=read:status=DATA:mime=Yg==;YWI=\x07\x1b]5522;type=read:status=DONE\x07");
    assert_eq!(q.deny(), b"\x1b]5522;type=read:status=EPERM\x07");
    let huge = clipboard::Content {
        mime: "z".repeat(4096),
        bytes: contents[0].bytes.clone(),
    };
    assert!(q.read_contents(&[huge]).is_some());
    tx.accept(begin());
    tx.accept(packet("type=wdata:mime=YQ==;Y"));
    assert!(matches!(tx.accept(end()), Some(Action::Reply(_))));
    for (part, other) in [
        ("Y", "type=wdata:mime=Yg=="),
        ("", "type=wdata:mime=YQ==;YWJjYWJjYWJj"),
        ("", "type=wdata:mime=YQ==;===="),
    ] {
        tx.accept(begin());
        tx.accept(packet(&format!("type=wdata:mime=YQ==;{part}")));
        assert!(matches!(tx.accept(packet(other)), Some(Action::Reply(_))));
        assert!(tx.accept(end()).is_none());
    }
    tx.accept(begin());
    for i in 0..66 {
        let mut name = Vec::new();
        clipboard::encode(i.to_string().as_bytes(), &mut name);
        tx.accept(packet(&format!(
            "type=wdata:mime={}",
            String::from_utf8(name).unwrap()
        )));
    }
    tx.accept(packet("type=wdata:mime=MA==;YQ=="));
    assert!(matches!(tx.accept(end()),Some(Action::Write(_,v)) if v.len()==64));
    tx.reset();
}

#[test]
fn decode_rgba_png() {
    let raw = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6,
        0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 16, 84, 50, 118, 1,
        0, 1, 89, 0, 171, 19, 42, 37, 171, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];
    let bitmap = graphics::Bitmap::from_png(raw, 4).unwrap();
    assert_eq!(bitmap.pixels(), &[17, 34, 51, 68]);
    assert_eq!((bitmap.width(), bitmap.height()), (1, 1));
    for i in 0..raw.len() {
        assert!(graphics::Bitmap::from_png(&raw[..i], 4).is_none());
    }
    assert!(graphics::Bitmap::from_png(raw, 3).is_none());
    assert_eq!(
        graphics::Bitmap::from_raw(1, 1, 4, bitmap.pixels(), 4).unwrap(),
        bitmap
    );
    assert_eq!(
        graphics::Bitmap::from_raw(1, 1, 3, &[1, 2, 3], 4)
            .unwrap()
            .pixels(),
        &[1, 2, 3, 255]
    );
    assert!(graphics::Bitmap::from_raw(1, 1, 1, &[], 4).is_none());
}

#[test]
fn user_paste_lists_formats_without_transmitting_contents() {
    let mut t = Terminal::new(10, 4, 0).unwrap();
    let formats = [clipboard::Content {
        mime: "a".into(),
        bytes: std::sync::Arc::new(vec![1]),
    }];
    assert!(t.clipboard_paste(false, &formats, b"tag").is_none());
    t.set_clipboard_host(true);
    t.feed(b"\x1b[?5522h");
    assert!(t.clipboard_paste(false, &formats, &[]).is_none());
    assert_eq!(t.clipboard_paste(true,&formats,b"tag").unwrap(),b"\x1b]5522;type=read:status=OK:loc=primary:pw=dGFn\x1b\\\x1b]5522;type=read:status=DATA:mime=Lg==:pw=dGFn;YQo=\x1b\\\x1b]5522;type=read:status=DONE:pw=dGFn\x1b\\");
    let q = KittyClipboard::parse(b"type=read:pw=dGFn:name=YXBw;YQ==", Terminator::St).unwrap();
    assert_eq!(q.grant().unwrap(), b"tag");
    assert_eq!(q.requester().unwrap(), "app");
    let q = KittyClipboard::parse(b"type=read:name=Cg==;YQ==", Terminator::St).unwrap();
    assert_eq!(q.grant(), None);
    assert_eq!(q.requester(), None);
}

#[test]
fn negotiate_snapshot_version_without_losing_state() {
    let mut t = Terminal::new(8, 3, 8).unwrap();
    t.feed(b"\x07\xe7");
    assert_eq!(t.snapshot_version(), 1);
    let original = t.snapshot_for_reader(1, 2048).unwrap();
    assert_eq!(
        t.snapshot_for_reader(0, 2048),
        Err(SnapshotError::UnsupportedVersion)
    );
    let mut t = Terminal::restore(&original).unwrap();
    t.feed(b"\x95\x8c");
    assert_eq!(t.take_events(), [Event::Bell]);
    t.set_image_limit(4096);
    assert_eq!(t.snapshot_version(), 2);
    assert_eq!(
        t.snapshot_for_reader(1, 0),
        Err(SnapshotError::UnsupportedVersion)
    );
    let mut t = Terminal::restore(&t.snapshot_for_reader(2, 4096).unwrap()).unwrap();
    t.feed(b"\x1bPq#1;2;0;100;0~\x1b\\");
    // A Sixel moved the cursor away from the wide character.
    assert_eq!(t.snapshot_version(), 6);
    assert_eq!(Terminal::restore(&t.snapshot().unwrap()).unwrap(), t);
    t.feed(b"Z");
    assert_eq!(t.snapshot_version(), 3);
    let image = t.snapshot().unwrap();
    assert_eq!(
        t.snapshot_for_reader(2, 4096),
        Err(SnapshotError::UnsupportedVersion)
    );
    assert_eq!(t.snapshot_for_reader(3, 100), Err(SnapshotError::TooLarge));
    assert_eq!(t.snapshot_for_reader(4, 4096).unwrap(), image);
    assert_eq!(
        Terminal::restore(&image).unwrap().snapshot().unwrap(),
        image
    );
}

#[test]
fn hard_lines_keep_history_storage_and_pending_wrap_on_resize() {
    let mut t = Terminal::new(6, 2, 5).unwrap();
    t.feed(b"one\r\ntwo\r\nthree!");
    let first = &t.history()[0] as *const Row;
    assert!(t.cursor().pending);
    assert!(t.resize(8, 2));
    assert_eq!(&t.history()[0] as *const Row, first);
    assert_eq!(t.cursor().x, 6);
    assert!(!t.cursor().pending);
    assert!(t.resize(7, 2));
    assert_eq!(t.plain_text(), "two\nthree!");
    assert!(t.resize(3, 2));
    assert_eq!(t.history().len(), 3);
    assert_eq!(t.plain_text(), "ee!\n");
}

#[test]
fn compact_row_reuse_checks_palette_and_expansion() {
    let mut t = Terminal::new(8, 4, 0).unwrap();
    t.feed("\x1b[31m界a\r\n界a\r\n\x1b[32m界a\r\n界b".as_bytes());
    let rows = t.viewport();
    let a = &rows[0].cells;
    let b = &rows[1].cells;
    let c = &rows[2].cells;
    assert!(a.matches_compact(b));
    let snapshot = a.compact_snapshot().unwrap();
    assert!(snapshot.matches_compact(b));
    assert_eq!(a.storage.codes, c.storage.codes);
    assert!(!a.matches_compact(c));
    assert!(!c.matches_compact(&rows[3].cells));
    assert!(a.storage.expanded.get().is_none());
    assert_eq!(b[0].text, "界");
    assert!(!a.matches_compact(b));
    assert!(!b.matches_compact(a));
    assert!(b.compact_snapshot().is_none());
    assert!(!snapshot.matches_compact(b));
}

#[test]
fn blank_row_shortcut_preserves_spaces_styles_and_annotations() {
    let mut t = Terminal::new(8, 2, 0).unwrap();
    assert!(t.viewport()[0].cells.is_plain_blank());
    assert!(t.grid[0].cells.storage.expanded.get().is_none());
    t.feed(b" \r\n\x1b[41m\x1b[K");
    for row in t.viewport() {
        assert!(!row.cells.is_plain_blank());
    }
    let mut row = Row::new(8, Color::Default);
    row.cells[3].annotation.pin = 5;
    assert!(!row.cells.is_plain_blank());
    row.cells[3].annotation.pin = 0;
    assert!(row.cells.is_plain_blank());
}

#[test]
fn selection_direction_bounds_and_membership() {
    let a = TextPoint { row: 1, column: 7 };
    let b = TextPoint { row: 3, column: 2 };
    let mut s = Selection {
        start: a,
        end: b,
        rectangular: false,
    };
    let middle = TextPoint { row: 2, column: 0 };
    assert!(s.contains(middle));
    assert_eq!(s.order(), SelectionOrder::Forward);
    assert_eq!(s.ordered(true).order(), SelectionOrder::Reverse);
    s.rectangular = true;
    assert_eq!(s.order(), SelectionOrder::MirroredForward);
    assert!(!s.contains(middle));
    assert!(s.contains(a) && s.contains(b));
    assert_eq!(s.ordered(true).start.column, 7);
    std::mem::swap(&mut s.start, &mut s.end);
    assert_eq!(s.order(), SelectionOrder::MirroredReverse);
    assert_eq!(s.ordered(false).start.column, 2);
}

#[test]
fn event_records_drain_once_and_survive_restore() {
    let mut t = Terminal::new(8, 2, 0).unwrap();
    t.feed(b"\x07\x1b]2;Hi\x07\x1b[5n");
    let saved = t.snapshot().unwrap();
    let records = b"\x00\x02\x02\0\0\0Hi\x06\x04\0\0\0\x1b[0n";
    assert_eq!(t.take_event_bytes().unwrap(), records);
    assert!(t.take_event_bytes().unwrap().is_empty());
    let mut restored = Terminal::restore(&saved).unwrap();
    assert_eq!(restored.take_event_bytes().unwrap(), records);
    assert!(restored.take_events().is_empty());
}

#[test]
fn height_shrink_retires_only_unpinned_background_rows() {
    for mode in ["", "\x1b[?7l", "\x1b[?1049h"] {
        for width in [6, 8, 10] {
            let mut t = Terminal::new(8, 5, 4).unwrap();
            t.feed(format!("{mode}1\r\n2\r\n3\r\n\x1b[43m\x1b[J\x1b[H").as_bytes());
            // Exercise both expanded and compact rows in one resize.
            assert_eq!(t.viewport()[4].cells[1].style.bg, Color::Indexed(3));
            assert!(t.resize(width, 3));
            assert_eq!(t.plain_text(), "1\n2\n3");
            assert!(t.history().is_empty());
        }
    }
    let mut alt = Terminal::new(8, 4, 0).unwrap();
    alt.feed(b"\x1b[?1049h1\r\n2\r\n3\r\n\x1b[43m\x1b[K\x1b[7G  \x1b[H");
    assert!(alt.resize(6, 3));
    assert_eq!(alt.plain_text(), "1\n2\n3");
    let mut t = Terminal::new(8, 5, 1).unwrap();
    t.feed(b"1\r\n2\r\n3\r\n\x1b[43m\x1b[J\x1b[H");
    assert!(t.resize(8, 4));
    assert_eq!(t.viewport()[3].cells[0].style.bg, Color::Indexed(3));
    t.grid[3].cells[0].annotation.pin = 7;
    assert!(t.resize(8, 3));
    assert_eq!(t.history().len(), 1);
}

#[test]
fn run_visits_preserve_glyphs_styles_and_cell_boundaries() {
    let mut t = Terminal::new(16, 2, 0).unwrap();
    t.feed("aaa\x1b[31maaa界界  ".as_bytes());
    let cells = &t.viewport()[0].cells;
    let mut expected = Vec::new();
    cells.visit(|k, text, style| expected.push((k, text.to_string(), style)));
    for expanded in [false, true] {
        if expanded {
            assert_eq!(cells[0].text, "a");
        }
        let mut actual = Vec::new();
        let mut sizes = Vec::new();
        cells.visit_runs(|n, k, text, style| {
            sizes.push(n);
            for _ in 0..n {
                actual.push((k, text.to_string(), style));
            }
        });
        assert_eq!(expected, actual);
        if !expanded {
            assert_eq!(sizes, [3, 3, 1, 1, 1, 1, 2, 4]);
            assert!(cells.storage.expanded.get().is_none());
        } else {
            assert_eq!(sizes, [1; 16]);
        }
    }
}

#[test]
fn partial_erase_keeps_compact_rows_and_repairs_split_pairs() {
    for command in [
        "\x1b[3G\x1b[K",
        "\x1b[2G\x1b[1K",
        "\x1b[3G\x1b[J",
        "\x1b[2G\x1b[1J",
    ] {
        let mut compact = Terminal::new(9, 2, 0).unwrap();
        let mut expanded = Terminal::new(9, 2, 0).unwrap();
        for t in [&mut compact, &mut expanded] {
            t.feed("a界b界c\x1b[42m".as_bytes());
        }
        assert_eq!(expanded.grid[0].cells[1].kind, CellKind::Wide);
        compact.feed(command.as_bytes());
        expanded.feed(command.as_bytes());
        assert!(compact.grid[0].cells.storage.expanded.get().is_none());
        assert_eq!(compact.grid[0], expanded.grid[0]);
        for x in [1, 2] {
            assert_eq!(compact.grid[0].cells[x], Cell::blank(Color::Indexed(2)));
        }
    }
    let row = Row::new(5, Color::Indexed(1));
    assert!(!row.cells.is_plain_blank());
}

#[test]
fn reader_budget_rejects_bitmap_payload_without_discarding_it() {
    let mut t = Terminal::new(8, 2, 0).unwrap();
    t.set_image_limit(8192);
    t.feed(b"\x1bPq#1!256~\x1b\\");
    let usage = t.image_usage().unwrap();
    assert_eq!(usage.decoded_bytes, 6144);
    assert_eq!(t.snapshot_for_reader(2, 2048), Err(SnapshotError::TooLarge));
    let image = t.snapshot_for_reader(2, 16384).unwrap();
    let restored = Terminal::restore(&image).unwrap();
    assert_eq!(restored.image_usage().unwrap().decoded_bytes, 6144);
}

#[test]
fn random_access_preserves_compact_rows() {
    let mut t = Terminal::new(10, 2, 0).unwrap();
    t.feed("\x1b[31mA界\r\ne\u{301}".as_bytes());
    let mut buf = [0; 4];
    for row in t.viewport() {
        let cells = &row.cells;
        let mut x = 0;
        cells.visit(|kind, text, style| {
            assert_eq!(cells.read(x, &mut buf), Some((kind, text, style)));
            x += 1;
        });
        assert!(cells.read(10, &mut buf).is_none());
    }
    assert!(t.viewport()[0].cells.storage.expanded.get().is_none());
    assert_eq!(t.plain_text(), "A界\ne\u{301}");
}

#[test]
fn line_feed_below_scroll_region_cancels_delayed_wrap() {
    let mut t = Terminal::new(3, 3, 4).unwrap();
    t.feed(b"\x1b[1;2r\x1b[3;3HX");
    assert!(t.cursor().pending);
    t.feed(b"\n");
    assert!(!t.cursor().pending);
    assert_eq!((t.cursor().x, t.cursor().y), (2, 2));
    t.feed(b"Y");
    assert_eq!(t.plain_text(), "\n\n  Y");
    assert!(t.history().is_empty());
}

#[test]
fn word_selection_follows_wide_owners_and_wraps() {
    let mut t = Terminal::new(4, 3, 10).unwrap();
    t.feed("abc界!\r\n$  x\r\ny".as_bytes());
    let pt = |row, column| TextPoint { row, column };
    let word = t.select_word(pt(0, 0)).unwrap();
    assert_eq!(t.extract(word).unwrap(), "abc界!");
    for p in [pt(0, 3), pt(1, 0), pt(1, 1), pt(1, 2)] {
        assert_eq!(t.select_word(p), Some(word));
    }
    assert_eq!(t.select_word(pt(1, 3)), None);
    assert_eq!(t.select_word_between(pt(1, 3), pt(0, 0)), Some(word));
    let spaces = t.select_word_between(pt(1, 3), pt(2, 0)).unwrap();
    assert_eq!((spaces.start, spaces.end), (pt(2, 0), pt(2, 2)));
    assert_eq!(t.extract(spaces).unwrap(), "$");
    assert_eq!(t.select_word(pt(2, 3)).unwrap().end, pt(2, 3));
    assert_eq!(t.select_word(pt(3, 0)).unwrap().start, pt(3, 0));
    assert_eq!(t.select_word(pt(0, 4)), None);
    assert_eq!(t.select_word_between(pt(0, 0), pt(4, 0)), None);
}

#[test]
fn word_selection_stops_at_unowned_spacers() {
    let mut t = Terminal::new(4, 2, 0).unwrap();
    let at = |row, column| TextPoint { row, column };
    t.feed(b"foo");
    assert_eq!(t.select_word_between(at(1, 3), at(0, 0)), t.select_word(at(0, 1)));
    assert_eq!(t.select_word_between(at(1, 3), at(1, 1)), None);
    // An orphan must never borrow a glyph outside its logical line.
    t.grid[0].cells[3].kind = CellKind::Padding;
    t.grid[1].cells[3].kind = CellKind::Padding;
    assert_eq!(t.select_word(at(0, 3)), None);
    assert_eq!(t.select_word(at(1, 3)), None);
}

#[test]
fn color_scheme_reporting_tracks_negotiation() {
    let mut t = Terminal::new(8, 3, 0).unwrap();
    assert_eq!(t.encode_color_scheme(true), b"");
    t.feed(b"\x1b[?2031h");
    assert_eq!(t.encode_color_scheme(false), b"\x1b[?997;2n");
    assert_eq!(t.encode_color_scheme(true), b"\x1b[?997;1n");
    t.feed(b"\x1b[?2031s\x1b[?2031l");
    assert_eq!(t.encode_color_scheme(false), b"");
    t.feed(b"\x1b[?2031r");
    assert_eq!(t.encode_color_scheme(true), b"\x1b[?997;1n");
    t.feed(b"\x1bc");
    assert_eq!(t.encode_color_scheme(true), b"");
}

#[test]
fn standalone_width_and_legacy_attachments() {
    for (text, width) in [
        ("\r\n\u{300}\u{115f}\u{1161}\u{3164}\u{ffa0}\u{1ade}", 0),
        ("a\u{ad}\u{9be}\u{ff9e}\u{fff9}\u{13430}", 1),
        ("界🇹🏽\u{2e3a}\u{1f1ae}\u{3fffd}", 2),
    ] {
        for ch in text.chars() {
            assert_eq!(codepoint_width(ch), width);
        }
    }
    let mut t = Terminal::new(8, 2, 0).unwrap();
    t.feed("\x1b[?2027l❤️⌚︎1️⃣각".as_bytes());
    let cells = &t.viewport()[0].cells;
    assert_eq!(cells[0].text, "❤️");
    assert_eq!(cells[0].kind, CellKind::Single);
    assert_eq!(cells[1].text, "⌚︎");
    assert_eq!(cells[1].kind, CellKind::Wide);
    assert_eq!(cells[3].text, "1\u{20e3}");
    assert_eq!(cells[4].text, "각");
    assert_eq!(t.cursor().x, 6);
    t.feed("\x1b[?2027h❤️".as_bytes());
    assert!(t.cursor().pending);
    assert_eq!(t.viewport()[0].cells[7].kind, CellKind::Tail);
}

#[test]
fn restoring_cluster_mode_rebuilds_legacy_context() {
    let mut t = Terminal::new(4, 2, 0).unwrap();
    t.feed("\x1b[?2027s\x1b[?2027la\u{200b}\x1b[?2027r\u{301}".as_bytes());
    assert_eq!(t.viewport()[0].cells[0].text, "a\u{200b}\u{301}");
    t.feed("\x1b[?2027l☝️👩️".as_bytes());
    assert_eq!(t.viewport()[0].cells[1].text, "☝");
    assert_eq!(t.viewport()[0].cells[2].text, "👩");
    t.feed("\u{301}".repeat(100).as_bytes());
    assert_eq!(t.viewport()[0].cells[2].text.len(), 128);
}

#[test]
fn visit_damage_once_in_display_order() {
    let mut t = Terminal::new(10, 4, 0).unwrap();
    let mut rows = Vec::new();
    t.visit_dirty_rows(|y| rows.push(y));
    assert_eq!(rows, vec![0, 1, 2, 3]);
    t.feed(b"\x1b[4;1HX\x1b[2;2HY\x1b[2;3HZ");
    rows.clear();
    t.visit_dirty_rows(|y| rows.push(y));
    assert_eq!(rows, vec![1, 3]);
    assert!(t.take_dirty_rows().is_empty());
    assert!(t.resize(10, 2));
    rows.clear();
    t.visit_dirty_rows(|y| rows.push(y));
    assert_eq!(rows, vec![0, 1]);
}

#[test]
fn indic_display_context_is_independent_of_unicode_boundaries() {
    let mut state = GraphemeState::new();
    assert!(state.push('a'));
    assert!(!state.push('\u{94d}'));
    assert!(state.push('त'));
    let mut t = Terminal::new(4, 2, 0).unwrap();
    t.feed("abca\u{94d}\u{308}".as_bytes());
    let mut resumed = Terminal::restore(&t.snapshot().unwrap()).unwrap();
    resumed.feed("त".as_bytes());
    assert_eq!(resumed.viewport()[0].cells[3].kind, CellKind::Padding);
    assert_eq!(resumed.viewport()[1].cells[0].text, "a\u{94d}\u{308}त");
    assert_eq!(resumed.viewport()[1].cells[1].kind, CellKind::Tail);
}

#[test]
fn height_cycles_preserve_last_row_columns_and_delayed_wraps() {
    for width in [1, 2, 8] {
        for count in [0, width - 1, width] {
            let mut t = Terminal::new(width, 4, 100).unwrap();
            t.feed(b"\r\n\r\n\r\n\r\n\r\n");
            t.feed(&vec![b'x'; count as usize]);
            let before = t.cursor();
            for rows in [1, 6, 2, 4] {
                assert!(t.resize(width, rows));
                let c = t.cursor();
                assert_eq!((c.x, c.y, c.pending), (before.x, rows - 1, before.pending));
                assert_eq!(t.history().len() + rows as usize, 6);
            }
        }
    }
}

#[test]
fn damage_words_match_individual_flags() {
    let mut flags = super::Damage::empty(1);
    let mut seed = 7501u32;
    for rows in [1, 63, 64, 65, 127, 128, 129, 257, u16::MAX, 4] {
        flags.reset(rows);
        let mut visible = Vec::new();
        flags.visit(|y| visible.push(y));
        assert_eq!(visible, (0..rows).collect::<Vec<_>>());
        for _ in 0..16 {
            let mut expected = vec![false; rows as usize];
            for _ in 0..4 {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let a = seed as u16 % rows;
                let b = (seed >> 16) as u16 % rows;
                let start = a.min(b);
                let end = a.max(b);
                flags.mark_range(start, end);
                flags.mark(end as usize);
                expected[start as usize..=end as usize].fill(true);
            }
            let mut next = 0;
            for y in 0..rows {
                assert_eq!(flags.contains(y), expected[y as usize]);
            }
            flags.visit(|y| {
                assert!(next <= y && expected[y as usize]);
                next = y + 1;
                expected[y as usize] = false;
            });
            assert!(expected.iter().all(|v| !*v));
        }
    }
}

#[test]
fn partial_scroll_damage_survives_a_checkpoint() {
    let mut t = Terminal::new(4, 194, 0).unwrap();
    t.take_dirty_rows();
    t.feed(b"X\x1b[64;130r\x1b[130;1H\n\x1b[194;1HY");
    let image = t.snapshot().unwrap();
    let mut copy = Terminal::restore(&image).unwrap();
    assert_eq!(copy.snapshot().unwrap(), image);
    let mut rows = vec![0];
    rows.extend(63..130);
    rows.push(193);
    assert_eq!(copy.take_dirty_rows(), rows);
    assert_eq!(t.take_dirty_rows(), rows);
}

#[test]
fn tabs_preserve_delayed_wrap_and_distinguish_zero_from_omission() {
    let mut t = Terminal::new(18, 3, 0).unwrap();
    t.feed(b"\x1b[10G\x1b[0I\x1b[0Z\x1b[2;1I\x1b[2;1Z");
    assert_eq!(t.cursor.x, 9);
    t.feed(b"\x1b[I");
    assert_eq!(t.cursor.x, 16);
    t.feed(b"AB\t\x1b[I\x1b[Z");
    assert_eq!(t.cursor.x, 16);
    assert!(t.cursor.pending);
    let mut restored = Terminal::restore(&t.snapshot().unwrap()).unwrap();
    restored.feed(b"C");
    assert_eq!(restored.viewport()[1].cells[0].text, "C");
    assert_eq!(restored.cursor.x, 1);
}

#[test]
fn sgr_subparameters_keep_color_and_underline_groups_separate() {
    let data = b"\x1b[1;4:3;38:2:1:2:3;48:5:4;58:2::5:6:7mX\x1b[59;24;38:2:0:8:9:10mY";
    for split in 0..=data.len() {
        let mut t = Terminal::new(4, 2, 0).unwrap();
        t.feed(&data[..split]);
        t.feed(&data[split..]);
        let row = &t.viewport()[0].cells;
        assert_eq!(row[0].style, Style {
            fg: Color::Rgb(1, 2, 3),
            bg: Color::Indexed(4),
            flags: Style::BOLD | Style::UNDERLINE,
            underline: 3,
            underline_color: Color::Rgb(5, 6, 7),
        });
        assert_eq!(row[1].style, Style {
            fg: Color::Rgb(8, 9, 10),
            bg: Color::Indexed(4),
            flags: Style::BOLD,
            ..Style::plain()
        });
    }
    let mut t = Terminal::new(4, 2, 0).unwrap();
    t.feed(b"\x1b[38:2:1:2;3mA\x1b[0;4:6;58:5:8mB");
    t.feed(b"\x1b[0;1:2:3;32mC\x1b[0;48:2::4:5:6;38:5:1mD");
    assert_eq!(t.viewport()[0].cells[2].style, Style {
        fg: Color::Indexed(2),
        ..Style::plain()
    });
    assert_eq!(t.viewport()[0].cells[3].style.bg, Color::Rgb(4, 5, 6));
    assert_eq!(t.viewport()[0].cells[0].style.flags, Style::ITALIC);
    assert_eq!(t.viewport()[0].cells[1].style.underline, 1);
    assert_eq!(t.viewport()[0].cells[1].style.underline_color, Color::Indexed(8));
}

#[test]
fn native_and_portable_layout_calls_accept_boundary_inputs() {
    // Exercise the Rust call sites in hybrid builds as well as the model.
    for end in [0, 1, 63, 64, 65, u16::MAX] {
        for start in [0, 1, 64, 128, u16::MAX] {
            let span = end.saturating_sub(start).min(64);
            assert_eq!(wrap::damage_span(end, start), span);
            for count in [0, 1, 64, u16::MAX] {
                let next = start.saturating_add(count).min(end);
                assert_eq!(wrap::reflow_advance(start, count, end), next);
            }
        }
    }
    for pixels in [0, 1, 65535, u32::MAX] {
        for offset in [0, 1, 255, u32::MAX] {
            assert_eq!(wrap::placement_end(pixels, offset), pixels.saturating_add(offset));
        }
    }
}

#[test]
fn sgr_preserves_pending_wrap_for_whole_and_split_sequences() {
    for pending in [false, true] {
        for data in [b"\x1b[0m".as_slice(), b"\x1b[38;2;1;2;3m", b"\x1b[48:2::1:2:3m"] {
            for split in 0..=data.len() {
                let mut t = Terminal::new(3, 2, 0).unwrap();
                t.feed(if pending { b"abc" } else { b"a" });
                let before = t.cursor();
                t.feed(&data[..split]);
                t.feed(&data[split..]);
                assert_eq!(t.cursor(), before);
                assert_eq!(Some(t.cursor().pending), wrap::after_csi(pending, b'm'));
                t.feed(b"X");
                assert_eq!(t.cursor().y, pending as u16);
            }
        }
    }
}

#[test]
fn bulk_scrollback_matches_single_bytes_across_evictions() {
    for (width, height, limit, page) in [(1, 1, 1, 1), (2, 3, 3, 1), (8, 2, 8, 3), (16, 65, 3, 7)] {
        let mut t = Terminal::with_history_pages(width, height, limit, page).unwrap();
        t.feed("\x1b[42m中e\u{301}\x1b[0m\r\n".repeat(80).as_bytes());
        let mut slow = Terminal::restore(&t.snapshot().unwrap()).unwrap();
        for input in [
            b"abcdefghijk\r\nhello\r\nshort\r\n".repeat(100),
            b"abcdefghijklmnopqrstuvwxyz".repeat(101),
            b"\x1b[?1049hstatus\r\n".to_vec(),
            b"alternate screen\r\n".repeat(70),
            b"\x1b[?1049l\x1b[6n".to_vec(),
        ] {
            assert_eq!(t.take_dirty_rows(), slow.take_dirty_rows());
            let (used, added) = t.feed_with_history(&input);
            assert_eq!(used, input.len());
            let mut total = 0;
            for byte in input {
                let (used, count) = slow.feed_with_history(&[byte]);
                assert_eq!(used, 1);
                total += count.unwrap();
            }
            assert_eq!(added, Some(total));
            assert_eq!(t.snapshot().unwrap(), slow.snapshot().unwrap());
        }
    }
}

#[test]
fn layout_bounds_match_wide_arithmetic_on_all_builds() {
    for a in [0u64, 1, 4, 65, u64::MAX] {
        for b in [0u64, 3, 64, u64::MAX] {
            assert_eq!(wrap::reflow_top(a, b), a.saturating_sub(b));
            assert_eq!(wrap::reflow_skip(a, b), a.saturating_sub(b).saturating_sub(1));
            for limit in [0u64, 3, 4, 69, u64::MAX] {
                let fits = a as u128 + 4 + b as u128 <= limit as u128;
                assert_eq!(wrap::snapshot_fits(a, b, limit), fits);
            }
        }
    }
    for version in [0, 1, 5, 6, u16::MAX] {
        assert_eq!(wrap::snapshot_supported(version, 5), (1..=5).contains(&version));
    }
    for bit in [0, 1, 62, 63, 64, u16::MAX] {
        assert_eq!(wrap::damage_shift(bit), 63u16.saturating_sub(bit));
    }
}

#[test]
fn history_erase_keeps_delayed_wrap_through_resize() {
    let mut t = Terminal::new(5, 3, 128).unwrap();
    t.feed(&b"abcde".repeat(8));
    assert!(!t.history().is_empty());
    assert_eq!(t.feed_with_history(b"\x1b[3J"), (4, None));
    assert!(t.history().is_empty());
    assert!(t.cursor().pending);
    assert!(t.resize(10, 4));
    assert_eq!((t.cursor().x, t.cursor().y), (5, 1));
    t.feed(b"!");
    assert_eq!(t.plain_text(), "abcdeabcde\nabcde!\n\n");
}

#[test]
fn repeat_adjacent_scalar_with_wrap_and_split_snapshot() {
    let mut t = Terminal::new(6, 3, 5).unwrap();
    t.feed(b"\x1b[3b\x1b[4G\x1b[b\rab\x1b[7b");
    assert_eq!(t.plain_text(), "abbbbb\nbbb\n");
    assert!(t.viewport()[0].wrapped);
    t.feed(b"\x1b[31m\x1b[0b\x1b[2;3b");
    assert_eq!(t.cursor().x, 4);
    assert_eq!(t.viewport()[1].cells[3].style.fg, Color::Indexed(1));
    t.feed("\r\n界\x1b[2".as_bytes());
    let mut resumed = Terminal::restore(&t.snapshot().unwrap()).unwrap();
    t.feed(b"b\x1b[b");
    resumed.feed(b"b\x1b[b");
    assert_eq!(t, resumed);
    assert_eq!(t.plain_text(), "bbbb\n界界界\n界");
    assert_eq!(t.history().len(), 1);
    t.feed("\x1bce\u{301}\x1b[2b".as_bytes());
    assert_eq!(t.plain_text(), "e\u{301}ee\n\n");
}

#[test]
fn canceled_queries_dispatch_once_and_respect_queue_capacity() {
    for end in [24, 26] {
        let mut t = Terminal::new(5, 2, 0).unwrap();
        t.set_graphics_host(true);
        t.feed(&[7; 255]);
        t.feed(b"\x1bP+q5463;524742");
        assert_eq!(t.feed(&[end]), 0);
        assert_eq!(t.take_events().len(), 255);
        assert_eq!(t.feed(&[end]), 1);
        t.feed(b"\x1bP$qm");
        t.feed(&[end]);
        t.feed(b"\x1bPq~");
        t.feed(&[end, b'X']);
        assert_eq!(t.plain_text(), "X\n");
        assert_eq!(t.take_events(), vec![
            Event::PtyWrite(b"\x1bP1+r5463\x1b\\".to_vec()),
            Event::PtyWrite(b"\x1bP1+r524742=38\x1b\\".to_vec()),
            Event::PtyWrite(b"\x1bP1$r0m\x1b\\".to_vec()),
        ]);
    }
}

#[test]
fn repeat_register_survives_edits_and_screen_changes() {
    for (text, base) in [
        ("abcdef", "f"), ("一二三", "三"), ("e\u{301}", "e"),
        ("👩\u{200d}💻", "👩"), ("line\r\nrow\r\nend", "d"),
    ] {
        let data = format!("\x1b[?2027h{text}\x1b[2J\x1b[H\x1b[2b");
        for split in 0..=data.len() {
            let mut t = Terminal::new(8, 2, 5).unwrap();
            t.feed(&data.as_bytes()[..split]);
            let mut resumed = Terminal::restore(&t.snapshot().unwrap()).unwrap();
            t.feed(&data.as_bytes()[split..]);
            resumed.feed(&data.as_bytes()[split..]);
            assert_eq!(resumed, t);
            assert_eq!(t.plain_text(), format!("{base}{base}\n"));
        }
    }
    let mut t = Terminal::new(8, 2, 1).unwrap();
    t.feed(b"A\x1b[?1049hB\x1b[?1049l\x1b[2b");
    assert_eq!(t.plain_text(), "ABB\n");
    t.feed(b"\x1bc\x1b[2b");
    assert_eq!(t.plain_text(), "\n");
    assert_eq!(t.previous_char, None);
}

#[test]
fn displaced_repeat_register_negotiates_only_when_needed() {
    let mut t = Terminal::new(8, 2, 4).unwrap();
    t.feed(b"ab\x1b[2;1H\x1b[2");
    assert_eq!(t.snapshot_version(), 6);
    assert_eq!(t.snapshot_for_reader(5, 0), Err(SnapshotError::UnsupportedVersion));
    let image = t.snapshot().unwrap();
    assert_eq!(&image[8..16], &[6, 0, 1, 0, b'b', 0, 0, 0]);
    assert_eq!(t.snapshot_with_limit(image.len() - 1), Err(SnapshotError::TooLarge));
    let mut resumed = Terminal::restore_with_limit(&image, image.len()).unwrap();
    assert_eq!(resumed.snapshot().unwrap(), image);
    resumed.feed(b"b");
    assert_eq!(resumed.plain_text(), "ab\nbb");
    assert_eq!(resumed.snapshot_version(), 1);
    let body = &image[..image.len() - 8];
    for end in 10..=16 {
        let mut short = body[..end].to_vec();
        short.extend_from_slice(&snapshot::checksum(&body[..end]).to_le_bytes());
        assert_eq!(Terminal::restore(&short), Err(SnapshotError::Invalid));
    }
    for (base, cp) in [(0u16, 65u32), (6, 65), (1, 7), (1, 0xd800), (1, 0x110000)] {
        let mut bad = body.to_vec();
        bad[10..12].copy_from_slice(&base.to_le_bytes());
        bad[12..16].copy_from_slice(&cp.to_le_bytes());
        let sum = snapshot::checksum(&bad);
        bad.extend_from_slice(&sum.to_le_bytes());
        assert_eq!(Terminal::restore(&bad), Err(SnapshotError::Invalid));
    }
}

#[test]
fn ghostty_wrap_restore_is_explicit_and_applies_to_both_screens() {
    let mut t = Terminal::new(18, 3, 4).unwrap();
    t.feed(b"\x1b[17GAB\x1b[Z\x1b7");
    let first = t.snapshot().unwrap();
    assert!(Terminal::restore(&first).unwrap().cursor.pending);
    assert_eq!(Terminal::restore_with_ghostty_wrap(&first, 1), Err(SnapshotError::TooLarge));
    let restored = Terminal::restore_with_ghostty_wrap(&first, first.len()).unwrap();
    assert!(!restored.cursor.pending && !restored.saved.pending);
    t.feed(b"\x1b[?47h\x1b[17GCD\x1b7");
    let image = t.snapshot().unwrap();
    let mut copy = Terminal::restore_with_ghostty_wrap(&image, image.len()).unwrap();
    assert!(copy.cursor.pending && copy.saved.pending);
    let primary = copy.primary.as_ref().unwrap();
    assert!(!primary.cursor.pending && !primary.saved.pending);
    copy.feed(b"\x1b[?47l\x1b8");
    assert!(!copy.cursor.pending && !copy.saved.pending);
    t.feed(b"\x1b[Z\x1b7\x1b[?47l");
    let image = t.snapshot().unwrap();
    let mut copy = Terminal::restore_with_ghostty_wrap(&image, image.len()).unwrap();
    copy.feed(b"\x1b[?47h");
    assert!(!copy.cursor.pending && !copy.saved.pending);
}

#[test]
fn storage_contracts_match_widened_arithmetic() {
    for a in [0u64, 1, 255, 256, 1023, 1024, 134217728, u64::MAX] {
        assert_eq!(wrap::snapshot_limit(a), a.min(128 << 20));
        for b in [0u64, 1, 256, 1024, 1025, u64::MAX] {
            let sum = a as u128 + b as u128;
            assert_eq!(wrap::queue_fits(a, b), sum <= 256);
            assert_eq!(wrap::snapshot_frame(a, b), a < b && b <= 1024);
            for c in [0u64, 1, 16, 256, u64::MAX] {
                assert_eq!(wrap::history_fits(a, b, c), sum <= c as u128);
                assert_eq!(wrap::pool_reuse(a, b, c), a.min(c.saturating_sub(b)));
                assert_eq!(wrap::reflow_capacity(c, a, b), c.min(a.saturating_add(b)));
                assert_eq!(wrap::reflow_floor(a, b, c), a.max(b).max(c));
            }
        }
    }
    for x in [0u16, 1, 17, 65534, 65535] {
        for cols in [0u16, 1, 18, 65535] {
            for flag in [0u16, 1, 7, 65535] {
                assert_eq!(wrap::snapshot_margins(x, flag, cols), x <= flag && flag < cols);
                assert_eq!(wrap::repeat_source(x, flag), x as u32 + (flag != 0) as u32);
                assert_eq!(wrap::restore_wrap(x, cols, flag), flag != 0 && x as u32 + 1 == cols as u32);
            }
        }
    }
}

#[test]
fn direct_height_transfer_matches_saved_cursor_path() {
    let mut t = Terminal::with_history_pages(9, 12, 90, 7).unwrap();
    t.feed(&"a界bc\r\n".repeat(65).into_bytes());
    let mut control = Terminal::restore(&t.snapshot().unwrap()).unwrap();
    control.feed(b"\x1b7");
    for rows in [7, 13, 4, 60, 23, 2, 12] {
        assert!(t.resize(9, rows));
        assert!(control.resize(9, rows));
        assert_eq!(t.cursor(), control.cursor());
        assert_eq!(t.viewport(), control.viewport());
        assert_eq!(t.history(), control.history());
        assert_eq!(t.take_dirty_rows(), control.take_dirty_rows());
    }
}

#[test]
fn isolated_visibility_matches_mode_lists_at_all_splits() {
    for raw in [b"\x1b[?25l", b"\x1b[?25h"] {
        let mut control = Terminal::new(3, 2, 0).unwrap();
        let setup = if raw[5] == b'h' { b"abc\x1b[?25l" } else { b"abc\x1b[?25h" };
        control.feed(setup);
        control.feed(b"\x1b[?25;25");
        control.feed(&raw[5..]);
        for split in 0..=raw.len() {
            let mut t = Terminal::new(3, 2, 0).unwrap();
            t.feed(setup);
            t.feed(&raw[..split]);
            t.feed(&raw[split..]);
            assert_eq!(t.cursor(), control.cursor());
            assert!(t.cursor().pending);
            assert_eq!(t.mode_enabled(true, 25), control.mode_enabled(true, 25));
        }
    }
}

#[test]
fn erase_visits_exactly_the_requested_rows() {
    for y in [0, 1, 2] {
        for op in [b'J', b'K'] {
            for mode in 0..=2 {
                let mut t = Terminal::new(3, 3, 0).unwrap();
                t.feed(b"abcdefghi");
                t.feed(&[27, b'[', b'1' + y, b';', b'2', b'H']);
                t.take_dirty_rows();
                t.feed(&[27, b'[', b'0' + mode, op]);
                let mut changed = Vec::new();
                for row in 0..3 {
                    if row == y || (op == b'J' && (mode == 2
                        || (mode == 0 && row > y) || (mode == 1 && row < y))) {
                        changed.push(row as u16);
                    }
                }
                assert_eq!(t.take_dirty_rows(), changed);
            }
        }
    }
}

#[test]
fn legacy_snapshot_without_a_repeat_source_keeps_it_empty_after_motion() {
    let mut t = Terminal::new(8, 2, 0).unwrap();
    t.feed(b"ABC\r");
    // A version 1 writer had no REP register to save at column zero.
    t.previous_char = None;
    let legacy = t.snapshot_for_reader(1, 4096).unwrap();
    let mut moved = Terminal::restore(&legacy).unwrap();
    moved.feed(b"\x1b[3C");
    let image = moved.snapshot().unwrap();
    assert_eq!(&image[8..16], &[6, 0, 1, 0, 0, 0, 0, 0]);
    let mut resumed = Terminal::restore(&image).unwrap();
    assert_eq!(resumed.snapshot().unwrap(), image);
    resumed.feed(b"\x1b[2b");
    assert_eq!(resumed.plain_text(), "ABC\n");
    resumed.feed(b"D\x1b[b");
    assert_eq!(resumed.plain_text(), "ABCDD\n");
    assert_eq!(resumed.snapshot_version(), 1);
}

#[test]
fn wide_run_reports_only_the_committed_repeat_source() {
    let mut t = Terminal::new(6, 2, 0).unwrap();
    t.feed("abc界".as_bytes());
    let cells = &mut t.grid[0].cells;
    let result = cells.wide_run(0, "甲乙丙".chars(), Style::plain());
    assert_eq!(result, (1, Some('甲')));
    assert_eq!(cells.wide_run(2, "乙".chars(), Style::plain()), (0, None));
    t.feed("\r甲乙丙\r\n\x1b[2b".as_bytes());
    assert_eq!(t.plain_text(), "甲乙丙\n丙丙");
}

#[test]
fn standalone_sgr_reset_preserves_pending_wrap_and_repeat() {
    for reset in [b"\x1b[m".as_slice(), b"\x1b[0m", b"\x1b[0;0m"] {
        for split in 0..=reset.len() {
            let mut t = Terminal::new(3, 2, 0).unwrap();
            t.feed(b"\x1b[1;4:3;38;5;4;48;5;2;58;5;6mabc");
            assert_ne!(t.style, Style::plain());
            t.feed(&reset[..split]);
            t.feed(&reset[split..]);
            assert_eq!(t.style, Style::plain());
            assert!(t.cursor.pending);
            t.feed(b"\x1b[2b");
            assert_eq!(t.plain_text(), "abc\ncc");
            assert_eq!(t.viewport()[1].cells[1].style, Style::plain());
        }
    }
}

#[test]
fn bottom_anchored_resize_preserves_right_edge_wrap_across_eviction() {
    let mut t = Terminal::with_history_pages(6, 6, 24, 3).unwrap();
    t.feed(&"ab界cd".repeat(35).into_bytes());
    let mut control = Terminal::restore(&t.snapshot().unwrap()).unwrap();
    control.feed(b"7");
    for rows in [5, 12, 6, 10, 2, 20, 3, 6] {
        for term in [&mut t, &mut control] {
            assert!(term.resize(6, rows));
            assert!(term.cursor.pending);
            term.feed(b"ABCDEF");
        }
        assert_eq!(t.cursor(), control.cursor());
        assert_eq!(t.viewport(), control.viewport());
        assert_eq!(t.history(), control.history());
        assert_eq!(t.grid.continued, control.grid.continued);
    }
}

#[test]
fn scalar_contracts_match_the_standard_library_and_hangul_ranges() {
    for cp in 0..=0x110000u32 {
        let ch = char::from_u32(cp);
        assert_eq!(wrap::triple_scalar(cp), ch.is_some_and(|c| c.len_utf8() == 3));
        assert_eq!(wrap::repeat_scalar(cp), ch.is_some_and(|c| !c.is_control()));
        let index = if (0xac00..=0xd7a3).contains(&cp) { cp - 0xac00 + 1 } else { 0 };
        assert_eq!(wrap::hangul_index(cp), index);
    }
}

#[test]
fn snapshot_and_reflow_contracts_match_widened_arithmetic() {
    for a in [0u16, 1, 2, 5, 6, 511, 512, u16::MAX] {
        for b in [0u16, 1, 2, 5, 6, 511, 512, u16::MAX] {
            assert_eq!(wrap::snapshot_style(a, b), a <= 511 && b <= 5);
            assert_eq!(wrap::reflow_free(a, b), a.saturating_sub(b));
            for n in [0, 1, 2, 5, 512, u16::MAX] {
                assert_eq!(wrap::snapshot_columns(a, b, n),
                           a <= b && b < n && (n == 1 || a != b));
                assert_eq!(wrap::reflow_inline(a, b, n), a == 0 && b <= n);
            }
        }
    }
    for a in [0u64, 1, 7, 8, 100, u64::MAX - 8, u64::MAX] {
        for b in [0u64, 1, 7, 8, 100, u64::MAX] {
            assert_eq!(wrap::snapshot_footer(a, b), a as u128 + 8 <= b as u128);
            assert_eq!(wrap::reflow_target(a as u32, b as u32),
                       a as u32 as u64 + b as u32 as u64 + 1);
            for n in [0, 1, 8, u64::MAX] {
                assert_eq!(wrap::snapshot_field(a, b, n), a <= b.min(n));
            }
        }
    }
}

#[test]
fn recycled_rows_share_the_history_budget_after_resize_and_page_turnover() {
    for page in [1, 3, 8, 13] {
        let mut t = Terminal::with_history_pages(8, 6, 11, page).unwrap();
        t.feed("a界e\u{301}\r\n".repeat(64).as_bytes());
        for rows in [4, 10, 3, 7, 2, 9, 6] {
            assert!(t.resize(8, rows));
            let mut cold = Terminal::restore(&t.snapshot().unwrap()).unwrap();
            assert!(cold.grid.spare.is_empty());
            for bytes in [b"01234567".as_slice(), b"\r\nrow", b"abcdefgh12345678", b"\r\n"] {
                assert_eq!(t.feed_with_history(bytes), cold.feed_with_history(bytes));
                assert!(t.grid.spare.len() + t.history.len() <= t.budget.limit());
                assert_eq!(t.snapshot().unwrap(), cold.snapshot().unwrap());
            }
        }
    }
}

#[test]
fn mouse_and_selection_contracts_cover_every_wire_value() {
    for n in 0..=u16::MAX {
        let buttons = [255, 0, 2, 1, 64, 65, 66, 67, 128, 129];
        assert_eq!(wrap::mouse_button(n), *buttons.get(n as usize).unwrap_or(&255));
        assert_eq!(wrap::mouse_offset(n), u32::from(n) + 32);
        let fits = u8::try_from(u32::from(n) + 32).is_ok();
        assert_eq!(wrap::legacy_mouse(n, 223), fits);
        assert_eq!(wrap::legacy_mouse(223, n), fits);
        for other in [0, 79, 80, u16::MAX] {
            assert_eq!(wrap::selection_corners(n, other), (n.min(other), n.max(other)));
            assert_eq!(wrap::selection_columns(n, other, 80), n.max(other) < 80);
            let i = n as u64;
            let end = other as u64;
            assert_eq!(wrap::selection_step(i, end), end.clamp(i.saturating_sub(1), i + 1));
        }
    }
}

#[test]
fn animation_deletion_matches_root_and_extra_frame_numbering() {
    for count in 2..=32u64 {
        for n in (0..=count + 2).chain([u64::MAX]) {
            let removed = n.clamp(1, count) - 1;
            let slot = removed.saturating_sub(1);
            assert_eq!(wrap::frame_delete(n, count), removed);
            assert_eq!(wrap::frame_slot(removed), slot);
            assert_eq!(wrap::frame_insert(n, count), n.checked_sub(1).unwrap_or(count).min(count));
            for current in 0..count {
                let reset = current == count - 1 || slot == current;
                let next = if reset {
                    current.min(count - 2)
                } else {
                    current - u64::from(current > slot)
                };
                assert_eq!(wrap::frame_after_delete(current, count - 1, slot), (next, reset));
            }
        }
    }
}

#[test]
fn image_placement_and_composition_use_wide_reference_arithmetic() {
    let values = [0, 1, 2, 79, 80, i32::MAX as u32, 1 << 31, u32::MAX];
    for a in values {
        assert_eq!(wrap::next_nonzero(a), a.wrapping_add(1).max(1));
        assert_eq!(wrap::frame_gap(a), (a as i32).max(0) as u32);
        for x in 0..80 {
            let end = u64::from(x) + u64::from(a);
            let dest = if end < 80 { (end as u16, false) } else { (0, true) };
            assert_eq!(wrap::image_destination(x, a, 80), dest);
        }
        for b in values {
            for size in values {
                assert_eq!(wrap::frame_overlap(a, b, size), a.abs_diff(b) < size);
                assert_eq!(wrap::frame_inside(a, size, b), size <= b.saturating_sub(a));
                let lines = a.saturating_sub(1) as u64 + u64::from(b != 0);
                assert_eq!(wrap::image_lines(a, b, size) as u64, lines.min(size as u64));
            }
        }
    }
}

#[test]
fn standalone_palette_and_line_erase_match_padded_parameters() {
    for code in (30..=37).chain(40..=47).chain(90..=97) {
        let sequence = format!("\x1b[{code}m\x1b[2K");
        for split in 0..=sequence.len() {
            let mut direct = Terminal::new(6, 2, 0).unwrap();
            let mut general = Terminal::new(6, 2, 0).unwrap();
            for t in [&mut direct, &mut general] {
                t.feed("\x1b[1;4:3;38;5;4;48;5;2;58;5;6mab界cd".as_bytes());
                assert!(t.cursor.pending);
            }
            let bytes = sequence.as_bytes();
            direct.feed(&bytes[..split]);
            direct.feed(&bytes[split..]);
            general.feed(format!("\x1b[0{code}m\x1b[02K").as_bytes());
            assert!(!direct.cursor.pending);
            assert_eq!(direct.style, general.style);
            assert_eq!(direct.viewport(), general.viewport());
            for t in [&mut direct, &mut general] {
                t.feed(b"\x1b[2b\x1b[6n");
            }
            assert_eq!(direct.snapshot().unwrap(), general.snapshot().unwrap());
        }
    }
}

#[test]
fn direct_height_transfers_match_saved_cursor_reconciliation() {
    for page in [1, 7, 64] {
        let mut t = Terminal::with_history_pages(16, 26, 128, page).unwrap();
        t.feed("a界e\u{301} xyz\r\n".repeat(120).as_bytes());
        let mut control = Terminal::restore(&t.snapshot().unwrap()).unwrap();
        control.feed(b"\x1b7");
        for rows in [16, 40, 26, 1, 65, 64, 63, 26, 16, 40, 26] {
            for term in [&mut t, &mut control] {
                assert!(term.resize(16, rows));
                term.feed(b"row\r\n");
            }
            assert_eq!(t.cursor(), control.cursor());
            assert_eq!(t.viewport(), control.viewport());
            assert_eq!(t.history(), control.history());
            assert_eq!(t.grid.continued, control.grid.continued);
        }
    }
}

#[test]
fn negotiated_codes_cover_the_entire_wire_domain() {
    for key in 0..=u16::MAX {
        let base = match key {
            6..=15 => 48 + (key - 6),
            20..=45 => 97 + (key - 20),
            _ => 0,
        };
        let kitty = match key {
            80..=89 => 57399 + (key - 80),
            133..=145 => 57376 + (key - 133),
            _ => 0,
        };
        assert_eq!(wrap::physical_ascii(key), base);
        assert_eq!(wrap::kitty_number(key), kitty);
        assert_eq!(wrap::keypad_digit(key), if kitty >= 57399 { kitty - 57399 + 48 } else { 0 });
        assert_eq!(wrap::control_digit(key), if (51..=55).contains(&key) { key - 51 + 27 } else { 0 });
        assert_eq!(wrap::keyboard_mask(key), key & !31 == 0);
        assert_eq!(wrap::tracking_mode(key), matches!(key, 0 | 9 | 1000 | 1002 | 1003));
        assert_eq!(wrap::mouse_format(key), matches!(key, 0 | 1005 | 1006 | 1015 | 1016));
    }
}

#[test]
fn margin_and_edit_bounds_match_widened_positions() {
    let values = [0u16, 1, 2, 7, 8, 9, 65534, 65535];
    for at in values {
        for edge in values {
            assert_eq!(wrap::report_axis(at, edge), u32::from(at.saturating_sub(edge)) + 1);
            for count in values {
                let sum = u32::from(at) + u32::from(count);
                assert_eq!(wrap::move_forward(at, count, edge) as u32, sum.min(edge as u32));
                assert_eq!(wrap::edit_end(at, count, edge), sum.min(edge as u32 + 1));
                let top = if at < edge { 0 } else { edge };
                assert_eq!(wrap::move_up(at, edge, count), at.saturating_sub(count).max(top));
                assert_eq!(wrap::left_step(at, edge, count), count.min(at.saturating_sub(edge)));
                let offset = u32::from(count.saturating_sub(1));
                assert_eq!(wrap::origin_position(count, at, edge) as u32, (at as u32 + offset).min(edge as u32));
            }
            for mode in [0, 1, 2] {
                let (a, b) = wrap::erase_span(at, edge, mode, true);
                for x in values {
                    let covered = x < edge && (mode == 2 || (mode == 0 && x >= at) || (mode == 1 && x <= at));
                    assert_eq!((a..b).contains(&x), covered);
                }
            }
        }
    }
}

#[test]
fn alternate_exit_keeps_the_live_autowrap_mode() {
    for mode in [47, 1047, 1049] {
        for (initial, changed, enabled) in [('h', 'l', false), ('l', 'h', true)] {
            let mut t = Terminal::new(4, 3, 0).unwrap();
            t.feed(format!("\x1b[?7{initial}\x1b[?7s\x1b[?{mode}h\x1b[?7{changed}").as_bytes());
            let mut restored = Terminal::restore(&t.snapshot().unwrap()).unwrap();
            for term in [&mut t, &mut restored] {
                term.feed(format!("\x1b[?{mode}l\x1b[?7$p12345").as_bytes());
                let value = if enabled { 1 } else { 2 };
                assert_eq!(term.take_events(), vec![Event::PtyWrite(
                    format!("\x1b[?7;{value}$y").into_bytes()
                )]);
                let cursor = term.cursor();
                assert_eq!((cursor.x, cursor.y), if enabled { (1, 1) } else { (3, 0) });
                term.feed(b"\x1b[?7r");
                assert_eq!(term.mode_enabled(true, 7), Some(!enabled));
            }
        }
    }
}

#[test]
fn repeated_height_changes_keep_mode_reports_and_full_history_stable() {
    let mut t = Terminal::with_history_pages(12, 26, 100, 7).unwrap();
    for row in 0..200 {
        t.feed(format!("line {row}\r\n").as_bytes());
    }
    let mut explicit = Terminal::restore(&t.snapshot().unwrap()).unwrap();
    for _ in 0..20 {
        for height in [16, 40, 26] {
            for terminal in [&mut t, &mut explicit] {
                terminal.feed(b"\x1b[?2026;2048h");
            }
            assert!(t.resize(12, height));
            assert!(explicit.resize_with_pixels(12, height, 0, 0));
            assert_eq!(t.take_events(), explicit.take_events());
            assert_eq!(t.snapshot().unwrap(), explicit.snapshot().unwrap());
        }
    }
}

#[test]
fn color_and_command_contracts_cover_all_u16_values() {
    for code in 0..=u16::MAX {
        let palette = match code {
            30..=37 | 40..=47 => code % 10,
            90..=97 | 100..=107 => 8 + code % 10,
            _ => 16,
        };
        assert_eq!(wrap::ansi_palette(code), palette);
        assert_eq!(wrap::sgr_group(code), matches!(code, 4 | 38 | 48 | 58));
        assert_eq!(wrap::underline_variant(code), if code < 6 { code } else { 1 });
        assert_eq!(wrap::indexed_color(code), u8::try_from(code).is_ok());
        assert_eq!(wrap::rgb_color(255, code, 0), code < 256);
        assert_eq!(wrap::command_key(code), code < 128 && (code as u8).is_ascii_alphabetic());
        assert_eq!(wrap::signed_key(code), matches!(code, 72 | 86 | 122));
        assert_eq!(wrap::literal_key(code as u64, 1), matches!(code, 97 | 100 | 111 | 116));
        assert_eq!(wrap::dedicated_mode(code), matches!(code, 6 | 7 | 25));
        assert_eq!(wrap::semantic_anchor(code), matches!(code, 0..=3 | 5..=7));
        assert_eq!(wrap::bank_images(code), code < 1025);
    }
}

#[test]
fn restored_image_identifiers_and_payloads_obey_limits() {
    for id in [0, 1, u32::MAX] {
        for parent in [0, 1, u32::MAX] {
            assert_eq!(wrap::image_ids(id, parent), !(id > 0 && parent > 0));
            for named in [0, 1, u32::MAX] {
                let automatic = parent > 0 && named == 0;
                assert_eq!(wrap::automatic_parent(parent, named), automatic);
                assert_eq!(wrap::parent_key(id, parent, named), id == 0 || automatic);
                assert_eq!(wrap::internal_key(id, named, true), id == 0);
                assert_eq!(wrap::internal_key(id, named, false), id == 0 || named == 0);
            }
        }
    }
    let cap = graphics::MAX_BYTES as u64;
    for n in [0, 1, 4096, 4097, cap - 1, cap, u64::MAX] {
        assert_eq!(wrap::bank_placements(n), n <= 4096);
        for m in [0, 1, cap, u64::MAX] {
            assert_eq!(wrap::transfer_budget(n, m), n as u128 + m as u128 <= cap as u128);
        }
    }
}

#[test]
fn erase_line_contract_matches_inclusive_cursor_rules() {
    for rows in [1, 2, 26, 65535] {
        for y in [0, 1, rows - 1, rows, u16::MAX] {
            for mode in 0..=2 {
                let next = y.saturating_add(1).min(rows);
                let expected = match mode {
                    0 => (y.min(rows), rows),
                    1 => (0, next),
                    _ => (0, rows),
                };
                assert_eq!(wrap::erase_lines(y, rows, mode, false), expected);
                assert_eq!(wrap::erase_lines(y, rows, mode, true), (y.min(rows), next));
            }
        }
    }
}

#[test]
fn batched_blank_lines_preserve_repeat_history_and_damage() {
    for (width, height, limit) in [(1, 1, 0), (2, 3, 5), (9, 4, 7), (16, 65, 80)] {
        let mut fast = Terminal::with_history_pages(width, height, limit, 3).unwrap();
        let mut slow = Terminal::with_history_pages(width, height, limit, 3).unwrap();
        for data in [
            "界\x1b[42me\u{301}\x1b[0m\r\n".repeat(70).into_bytes(),
            b"ok\r\n\r\n".repeat(40),
            b"\x1b[2b\r\nQ\r\n\r\n\x1b[b".to_vec(),
            b"\x1b[?1049hA\r\n\r\nB\r\n\r\n".repeat(23),
            b"\x1b[b\r\n\x1b[?1049lZ\r\n\r".to_vec(),
            b"\n\x1b[b\x1b[6n".to_vec(),
        ] {
            let (used, added) = fast.feed_with_history(&data);
            assert_eq!(used, data.len());
            let mut total = 0;
            for byte in data {
                let (used, count) = slow.feed_with_history(&[byte]);
                assert_eq!(used, 1);
                total += count.unwrap();
            }
            assert_eq!(added, Some(total));
            assert_eq!(fast.take_dirty_rows(), slow.take_dirty_rows());
            assert_eq!(fast.take_events(), slow.take_events());
            assert_eq!(fast.snapshot().unwrap(), slow.snapshot().unwrap());
        }
    }
}

#[test]
fn explicit_zero_edits_preserve_delayed_wrap_and_history() {
    for op in ['P', 'L', 'M', 'S', 'T', '@', 'X'] {
        for parameters in ["0", "00", "1;2", "1;2;3"] {
            let mut t = Terminal::new(4, 3, 10).unwrap();
            t.feed(b"1234\r\nabcd\r\nWXYZ");
            t.take_dirty_rows();
            let before = t.snapshot().unwrap();
            let mut expected = Terminal::restore(&before).unwrap();
            expected.take_dirty_rows();
            if matches!(op, '@' | 'X') && !parameters.contains(';') {
                expected.feed(format!("\x1b[{op}").as_bytes());
            }
            t.feed(format!("\x1b[{parameters}{op}").as_bytes());
            // A common report replaces the parser's last parameter buffer.
            t.feed(b"\x1b[6n");
            expected.feed(b"\x1b[6n");
            assert_eq!(t.take_events(), expected.take_events());
            assert_eq!(t.snapshot().unwrap(), expected.snapshot().unwrap(), "{parameters}{op}");
            if !matches!(op, '@' | 'X') || parameters.contains(';') {
                assert!(t.take_dirty_rows().is_empty());
            }
            t.feed(format!("\x1b[{op}").as_bytes());
            expected.feed(format!("\x1b[1;{op}").as_bytes());
            // A common report replaces the parser's last parameter buffer.
            t.feed(b"\x1b[6n");
            expected.feed(b"\x1b[6n");
            assert_eq!(t.take_events(), expected.take_events());
            assert_eq!(t.snapshot().unwrap(), expected.snapshot().unwrap());
        }
    }
}

#[test]
fn inactive_alternate_resizes_do_not_change_primary_history_transfers() {
    let mut plain = Terminal::new(8, 6, 32).unwrap();
    let mut retained = Terminal::new(8, 6, 32).unwrap();
    retained.feed(b"\x1b[?47hALT\x1b7\x1b[?47l\x1b[H");
    for t in [&mut plain, &mut retained] {
        t.feed(&b"abcd\r\n".repeat(50));
        t.take_dirty_rows();
    }
    for (width, height) in [(8, 12), (8, 3), (8, 9), (6, 5), (8, 6)] {
        for t in [&mut plain, &mut retained] {
            assert!(t.resize(width, height));
        }
        assert_eq!(plain.history(), retained.history());
        assert_eq!(plain.viewport(), retained.viewport());
        assert_eq!(plain.cursor(), retained.cursor());
        assert_eq!(plain.take_dirty_rows(), retained.take_dirty_rows());
    }
    retained.feed(b"\x1b[?47h\x1b8");
    assert!(retained.plain_text().starts_with("ALT"));
    assert_eq!((retained.cursor().x, retained.cursor().y), (3, 0));
}

#[test]
fn physical_input_tables_cover_all_wire_codes() {
    let operators = [95, 96, 104, 107, 90, 97, 98, 108];
    let modifiers = [61, 56, 51, 59, 62, 57, 52, 60];
    for code in 0..=u16::MAX {
        let pad = if (80..90).contains(&code) { 112 + (code - 80) } else { 0 };
        let suffix = if (121..125).contains(&code) { 80 + (code - 121) } else { 0 };
        assert_eq!(wrap::keypad_suffix(code), pad);
        assert_eq!(wrap::function_suffix(code), suffix);
        let simple = match code { 53 => 127, 58 => 13, 64 => 9, _ => 0 };
        assert_eq!(wrap::simple_key(code), simple);
        let index = operators.iter().position(|&k| k == code);
        assert_eq!(wrap::kitty_operator(code), index.map_or(0, |n| 57409 + n as u16));
        let index = modifiers.iter().position(|&k| k == code);
        assert_eq!(wrap::kitty_modifier(code), index.map_or(0, |n| {
            57441 + (n % 4) as u16 + 6 * (n / 4) as u16
        }));
        assert_eq!(wrap::control_null(code), matches!(code, 32 | 50 | 64));
        assert_eq!(wrap::control_delete(code), matches!(code, 56 | 63));
        assert_eq!(wrap::control_letter(code), matches!(code, 97..=104 | 106..=108 | 110..=122));
    }
}

#[test]
fn pointer_paste_and_edit_boundaries() {
    for code in 0..=u16::MAX {
        assert_eq!(wrap::mouse_sgr(code), matches!(code, 1006 | 1016));
        assert_eq!(wrap::x10_button(code), matches!(code, 1..=3));
        assert_eq!(wrap::paste_newline(code), matches!(code, 10 | 13));
        assert_eq!(wrap::paste_line(code, true), code);
        assert_eq!(wrap::paste_line(code, false), if code == 10 { 13 } else { code });
        assert_eq!(wrap::zero_edit(code), matches!(code, 76 | 77 | 80 | 83 | 84));
    }
    for n in [0, 1, 2, 31, u64::MAX] {
        assert_eq!(wrap::edit_parameters(n, false), n == 0);
        assert_eq!(wrap::edit_parameters(n, true), n <= 1);
    }
    for size in [0, 1, 8, u32::MAX] {
        assert_eq!(wrap::pixel_divisor(size), size.max(1));
    }
}

#[test]
fn clipboard_fields_and_listing_budget_never_wrap() {
    let bounds = [0, 1, 2, 63, 64, 128, 129, 256, 257, 4091, 4092, 4094, 1 << 26, u64::MAX];
    for n in bounds {
        assert_eq!(wrap::clipboard_selector(n), n < 2);
        assert_eq!(wrap::clipboard_packet(n), n as u128 + 5 <= 4096);
        assert_eq!(wrap::clipboard_slot(n), n <= 63);
        assert_eq!(wrap::mime_length(n), (1..=256).contains(&n));
        assert_eq!(wrap::grant_length(n), (1..=128).contains(&n));
        assert_eq!(wrap::clipboard_limit(n), n.min(1 << 26));
        for used in bounds {
            assert_eq!(wrap::listing_space(used, n), used as u128 + n as u128 + 2 <= 4096);
        }
    }
}

#[test]
fn editor_visibility_frames_match_streaming_parse_at_every_boundary() {
    for data in [
        b"\x1b[?25la\x1b[?25h".as_slice(),
        b"\x1b[?25l\x08 \x08\x1b[?25h",
        b"\x1b[?25l\r\n\x1b[K\x1b[?25h",
        b"\x1b[?25l\x1b[?25h\x1b[?25$p",
        b"\x1b[?25;7l\x1b[?250h\x1b[?25h",
    ] {
        let mut reference = Terminal::new(4, 3, 6).unwrap();
        reference.feed(b"\x1b[31mabcd");
        let initial = reference.snapshot().unwrap();
        for &byte in data {
            assert_eq!(reference.feed(&[byte]), 1);
        }
        let events = reference.take_events();
        let expected = reference.snapshot().unwrap();
        for split in 0..=data.len() {
            let mut t = Terminal::restore(&initial).unwrap();
            assert_eq!(t.feed(&data[..split]), split);
            assert_eq!(t.feed(&data[split..]), data.len() - split);
            assert_eq!(t.take_events(), events);
            assert_eq!(t.snapshot().unwrap(), expected);
        }
    }
    let mut t = Terminal::new(4, 3, 0).unwrap();
    t.feed(&[7; 225]);
    assert_eq!(t.feed(b"\x1b[?25l"), 5);
    assert!(t.cursor().visible);
    assert_eq!(t.take_events().len(), 225);
    assert_eq!(t.feed(b"l"), 1);
    assert!(!t.cursor().visible);
}

#[test]
fn cursor_and_erase_parameters_follow_command_arity() {
    for op in "ABCDEFGIJKZX`abdeHf".bytes() {
        let pair = matches!(op, b'H' | b'f');
        let bad = if pair { "2;3;4" } else { "2;3" };
        let good = if pair { "2;3" } else { "2" };
        for start in [b"\x1b[3;3H".as_slice(), b"\x1b[3;8HX"] {
            let mut t = Terminal::new(8, 5, 10).unwrap();
            t.feed(b"abcdefgh\r\n12345678\r\n");
            t.feed(start);
            let mut expected = Terminal::restore(&t.snapshot().unwrap()).unwrap();
            for byte in format!("\x1b[{bad}{}", op as char).bytes() {
                t.feed(&[byte]);
            }
            assert_eq!(t.cursor(), expected.cursor(), "{}", op as char);
            assert_eq!(t.viewport(), expected.viewport(), "{}", op as char);
            t.feed(format!("\x1b[{good};{}", op as char).as_bytes());
            expected.feed(format!("\x1b[{good}{}", op as char).as_bytes());
            assert_eq!(t.cursor(), expected.cursor(), "{}", op as char);
            assert_eq!(t.viewport(), expected.viewport(), "{}", op as char);
        }
    }
}

#[test]
fn relative_position_zero_cancels_wrap_without_advancing() {
    for op in ['a', 'e'] {
        let mut t = Terminal::new(5, 4, 0).unwrap();
        t.feed(b"\x1b[2;2H");
        t.feed(format!("\x1b[0{op}").as_bytes());
        assert_eq!((t.cursor().x, t.cursor().y), (1, 1));
        t.feed(format!("\x1b[{op}").as_bytes());
        let expected = if op == 'a' { (2, 1) } else { (1, 2) };
        assert_eq!((t.cursor().x, t.cursor().y), expected);
        t.feed(b"\x1b[2;5HX");
        assert!(t.cursor().pending);
        t.feed(format!("\x1b[0{op}").as_bytes());
        assert_eq!((t.cursor().x, t.cursor().y), (4, 1));
        assert!(!t.cursor().pending);
    }
}

#[test]
fn mode_and_command_classifiers_cover_all_codes() {
    for code in 0..=u16::MAX {
        assert_eq!(wrap::ansi_mode(code), matches!(code, 2 | 4 | 12 | 20));
        assert_eq!(wrap::fixed_reset(code), matches!(code, 1 | 5 | 7));
        assert_eq!(wrap::private_default(code), matches!(code, 7 | 25 | 1007 | 1035 | 1036 | 2027));
        assert_eq!(wrap::tracking_selector(code), code != 0 && wrap::tracking_mode(code));
        assert_eq!(wrap::format_selector(code), code != 0 && wrap::mouse_format(code));
        let member = |set: &[u8]| code <= 255 && set.contains(&(code as u8));
        assert_eq!(wrap::single_count(code), member(b"@ABCDEFGIJKXZ\x60abde"));
        assert_eq!(wrap::pair_command(code), member(b"Hfr"));
        assert_eq!(wrap::relative_zero(code), member(b"ae"));
        assert_eq!(wrap::primary_digit(code), member(b"0123456789"));
        assert_eq!(wrap::snapshot_base(code), (1..=5).contains(&code));
    }
    for count in [0, 1, 2, 3, u64::MAX] {
        for trailing in [0, 1, 2, u64::MAX] {
            assert_eq!(wrap::pair_parameters(count, trailing), count <= 1 + u64::from(trailing != 0));
        }
    }
}

#[test]
fn keyboard_tables_cover_unassigned_codes_and_aliases() {
    for code in 0..=u16::MAX {
        let lookup = |keys: &[u16], values: &[u8]| {
            keys.iter().position(|&k| k == code).map_or(0, |i| values[i] as u16)
        };
        let operators = &[90, 95, 96, 97, 104, 107];
        assert_eq!(wrap::pad_byte(code), lookup(operators, b"+./\r*-"));
        assert_eq!(wrap::pad_suffix(code), lookup(operators, b"knoMjm"));
        assert_eq!(wrap::control_unit(code), matches!(code, 47 | 95));
        assert_eq!(wrap::control_literal(code), matches!(code, 48 | 49 | 57));
        assert_eq!(wrap::control_mask(code), (92..=94).contains(&code));
        assert_eq!(wrap::legacy_byte(code), lookup(&[53, 58, 64, 120], b"\x7f\r\t\x1b"));
        assert_eq!(wrap::punctuation_key(code), lookup(
            &[1, 2, 3, 4, 5, 16, 46, 47, 48, 49, 50, 98], b"\x60\\[],=-.';/="));
        assert_eq!(wrap::backspace_mods(code), matches!(code, 0 | 2));
        assert_eq!(wrap::cursor_suffix(code), lookup(
            &[69, 71, 75, 76, 77, 78, 109, 110, 111, 112, 113, 114, 115], b"FHBDCAABCDEHF"));
        assert_eq!(wrap::tilde_number(code), lookup(
            &[55, 68, 70, 72, 73, 74, 116, 117, 118, 119, 123], &[29, 3, 28, 2, 6, 5, 2, 3, 5, 6, 13]));
        let kitty = |keys: &[u16], base: u16| {
            keys.iter().position(|&k| k == code).map_or(0, |i| base + i as u16)
        };
        assert_eq!(wrap::kitty_system(code), kitty(&[54, 149, 79, 148, 150], 57358));
        assert_eq!(wrap::kitty_navigation(code), kitty(
            &[112, 111, 109, 110, 118, 119, 114, 115, 116, 117, 113], 57417));
        assert_eq!(wrap::kitty_lock(code), matches!(code, 54 | 79));
        assert_eq!(wrap::kitty_unshifted(code), matches!(code, 55 | 70));
    }
}

#[test]
fn redraws_preserve_style_margins_and_snapshot_state_across_splits() {
    for setup in [
        b"12345678".as_slice(),
        b"\x1b[?69h\x1b[3;7s\x1b[2;1H",
        b"\x1b[?69h\x1b[3;7s\x1b[?6hAB",
        b"\x1b[48;2;1;2;3m\x1b]8;;https://example.org\x07xy",
        "界界界界".as_bytes(),
        b"\x1b[?1049h\x1b[4;8HZ",
    ] {
        for input in [
            b"\r\x1b[2K".as_slice(),
            b"\r\x1b[2K\x1b[36mRun\x1b[0m 50%\r\x1b[2Kok",
            b"\r\x1b[2;1K\x1b[6n",
            b"\r\r\n\r\x1b[2K\x1b[b",
        ] {
            let mut reference = Terminal::new(8, 4, 8).unwrap();
            reference.feed(setup);
            reference.take_dirty_rows();
            let start = reference.snapshot().unwrap();
            for &b in input {
                assert_eq!(reference.feed(&[b]), 1);
            }
            let expected = reference.snapshot().unwrap();
            for cut in 0..=input.len() {
                let mut t = Terminal::restore(&start).unwrap();
                assert_eq!(t.feed(&input[..cut]), cut);
                assert_eq!(t.feed(&input[cut..]), input.len() - cut);
                assert_eq!(t.snapshot().unwrap(), expected, "split at {cut}");
            }
        }
    }
}

#[test]
fn redraw_stops_at_a_full_event_queue() {
    let mut t = Terminal::new(4, 2, 0).unwrap();
    t.feed(b"text");
    t.feed(&[7; 255]);
    assert_eq!(t.feed(b"\r\x1b[2K\x07Z"), 6);
    assert!(!t.cursor().pending);
    assert_eq!(t.cursor().x, 0);
    assert_eq!(t.feed(b"Z"), 0);
    assert_eq!(t.take_events().len(), 256);
    assert_eq!(t.feed(b"Z"), 1);
    assert_eq!(t.plain_text(), "Z\n");
}

#[test]
fn prompt_and_style_tables_cover_every_u16() {
    for code in 0..=u16::MAX {
        let member = |set: &[u8]| code <= 255 && set.contains(&(code as u8));
        assert_eq!(wrap::prompt_break(code), member(b"ANL"));
        assert_eq!(wrap::prompt_start(code), member(b"ANP"));
        assert_eq!(wrap::prompt_input(code), member(b"BI"));
        assert_eq!(wrap::prompt_output(code), member(b"CD"));
        assert_eq!(wrap::bitmap_action(code), member(b"tTq"));
        let set = match code {
            1..=3 | 5 => 1 << (code - 1),
            7..=9 => 1 << (code - 2),
            53 => Style::OVERLINE,
            _ => 0,
        };
        let clear = match code {
            22 => Style::BOLD | Style::FAINT,
            23 | 25 => 1 << (code - 21),
            27..=29 => 1 << (code - 22),
            55 => Style::OVERLINE,
            _ => 0,
        };
        assert_eq!(wrap::sgr_set(code), set);
        assert_eq!(wrap::sgr_clear(code), clear);
        assert_eq!(wrap::sgr_foreground(code), matches!(code, 30..=37 | 90..=97));
        assert_eq!(wrap::sgr_background(code), matches!(code, 40..=47 | 100..=107));
        assert_eq!(wrap::sgr_extended(code), matches!(code, 38 | 48 | 58));
        let palette = [0, 1, 2, 3, 4, 5, 6, 7, 60, 61, 62, 63, 64, 65, 66, 67];
        assert_eq!(wrap::palette_offset(code), *palette.get(code as usize).unwrap_or(&8));
        let hex = b"0123456789ABCDEF".get(code as usize).copied().unwrap_or(0);
        assert_eq!(wrap::hex_digit(code), hex as u16);
    }
}

#[test]
fn status_and_color_lengths_include_overflow_edges() {
    for count in [0, 1, 2, 3, 4, 5, u64::MAX] {
        assert_eq!(wrap::status_length(count), count <= 2);
        for kind in [0, 1, 2, 3, 5, u64::MAX] {
            assert_eq!(wrap::indexed_fields(kind, count), kind == 5 && count > 1);
            assert_eq!(wrap::rgb_fields(kind, count), kind == 2 && count > 3);
        }
    }
}

#[test]
fn graphics_request_bounds_and_reply_rules() {
    for n in [0, 1, 2, 3, 100, 102, 16384, 16385, 65535, 65536, u32::MAX] {
        assert_eq!(wrap::sixel_parameter(n), u16::try_from(n).is_ok());
        assert_eq!(wrap::sixel_row(n), n <= 16384);
        assert_eq!(wrap::sixel_opaque(n), n != 1);
        for m in [0, 1, 2, 32, 100, 102, u32::MAX] {
            assert_eq!(wrap::named_image(n, m), (n, m) != (0, 0));
            assert_eq!(wrap::kitty_reply(n, m), n == 0 || (n, m) == (1, 0));
            assert_eq!(wrap::reply_frame(n, m), n == b'f' as u32 && m != 0);
            assert_eq!(wrap::raw_dimensions(n, m), n.min(m) != 0);
            assert_eq!(wrap::raw_frame(n, m), n != 100 && m == b'f' as u32);
            for id in [0, 1, 2, 100, n, m, u32::MAX] {
                assert_eq!(wrap::image_range(id, n, m), (n..=m).contains(&id));
            }
        }
    }
    let limit = graphics::MAX_BYTES as u64;
    for n in [0, 1, limit, limit + 1, u64::MAX] {
        assert_eq!(wrap::inflated_length(n), (1..=limit).contains(&n));
    }
}

#[test]
fn malformed_prompt_markers_leave_the_current_region_intact() {
    for marker in ["", "AA", "I0", "Lx", "界", "?"] {
        let mut t = Terminal::new(8, 3, 0).unwrap();
        t.feed(b"\x1b]133;A\x07$ \x1b]133;I\x07");
        let cursor = t.cursor();
        let packet = format!("\x1b]133;{marker};cl=m\x07");
        assert_eq!(t.feed(packet.as_bytes()), packet.len());
        assert_eq!(t.semantic(), Semantic::Input);
        assert_eq!(t.cursor(), cursor);
        t.feed(b"\r\n");
        assert_eq!(t.semantic(), Semantic::Output);
    }
}

#[test]
fn visibility_wrapped_keystrokes_preserve_modes_and_repeat_source() {
    for initial in [
        b"\x1b[2;4H!".as_slice(),
        b"ab\x1b[4h\r",
        b"\x1b[?7l1234",
        b"\x1b[?69h\x1b[2;3s",
        b"\x1b]8;;https://example.org\x07",
        "界\r".as_bytes(),
    ] {
        for op in [b'h', b'l'] {
            let mut t = Terminal::new(4, 2, 3).unwrap();
            t.feed(initial);
            let mut step = Terminal::restore(&t.snapshot().unwrap()).unwrap();
            let mut data = *b"\x1b[?25hZ\x1b[?25l\x1b[2b\x1b[?25$p";
            data[12] = op;
            for &ch in &data {
                assert_eq!(step.feed(&[ch]), 1);
            }
            assert_eq!(t.feed(&data), data.len());
            assert_eq!(t.take_events(), step.take_events());
            assert_eq!(t.snapshot().unwrap(), step.snapshot().unwrap());
        }
    }
}

#[test]
fn input_and_edit_classifiers_cover_all_wire_codes() {
    for code in 0..=u16::MAX {
        assert_eq!(wrap::vertical_up(code), matches!(code, 65 | 70));
        assert_eq!(wrap::vertical_down(code), matches!(code, 66 | 69 | 101));
        assert_eq!(wrap::absolute_row(code), matches!(code, 100 | 72 | 102));
        assert_eq!(wrap::edit_cells(code), matches!(code, 64 | 80 | 88));
        assert_eq!(wrap::edit_lines(code), matches!(code, 76 | 77));
        assert_eq!(wrap::delete_named(code), matches!(code, 105 | 110));
        assert_eq!(wrap::delete_position(code), matches!(code, 120 | 121 | 112 | 113));
        assert_eq!(wrap::mode_state(code), if code == 0 { 2 } else { 1 });
        assert_eq!(wrap::margin_end(code, 80), if code == 0 { 80 } else { code });
        assert_eq!(wrap::paste_space(code),
            matches!(code, 0 | 3..=5 | 8 | 15 | 17..=19 | 21..=23 | 26..=28 | 127));
        assert_eq!(wrap::shift_scalar(code as u32), matches!(code, 32 | 64..=127));
        assert_eq!(wrap::kitty_numeric(code), matches!(code, 80..=89 | 133..=145));
        assert_eq!(wrap::kitty_function(code), matches!(code, 121 | 122 | 124));
        assert_eq!(wrap::physical_alnum(code), matches!(code, 6..=15 | 20..=45));
        for mode in [0, 1, 2, 3, 65535] {
            assert_eq!(wrap::legacy_function(code, mode),
                matches!(code, 121..=124) && (mode == 0 || code != 123));
            assert_eq!(wrap::erase_request(code, mode), matches!(code, 74 | 75) && mode < 3);
        }
    }
}

#[test]
fn transfer_limits_use_widened_arithmetic() {
    for a in [0, 1, 2, 70, 256, 257, u64::MAX] {
        assert_eq!(wrap::alias_length(a), a <= 256);
        for b in [0, 1, 2, 70, u64::MAX] {
            assert_eq!(wrap::base64_padding(a, b), a == 0 || (a <= 2 && b == 0));
            assert_eq!(wrap::delete_last_frame(a, b), a == 1 && b == 70);
            for n in [0, 1, 128, u64::MAX] {
                assert_eq!(wrap::height_growth(a, b, n), b > a && b as u128 <= a as u128 + n as u128);
                assert_eq!(wrap::height_shrink(a, b, n), b < a && a as u128 <= b as u128 + n as u128);
            }
        }
    }
    for a in [0, 1, 2, 65535, 65536, u32::MAX] {
        assert_eq!(wrap::mouse_index(a), a.min(65535));
        for b in [0, 1, 2, 65536, u32::MAX] {
            assert_eq!(wrap::bottom_anchor(a, b), a as u64 + 1 == b as u64);
            assert_eq!(wrap::placement_matches(a, b), a == 0 || a == b);
            assert_eq!(wrap::replace_by_id(a, b), a == 1 && b == 0);
        }
    }
}

#[test]
fn standalone_sgr_snapshots_keep_exact_parameters_at_every_split() {
    for code in ["", "0", "00", "30", "37", "38", "39", "40", "47", "48", "49", "90", "97", "98", "99", "100", "107", "36;1"] {
        let data = format!("\x1b[{code}m");
        let mut reference = Terminal::new(3, 2, 0).unwrap();
        reference.feed(b"\x1b[1;4:3;48;5;7;58;5;6mxyz");
        let start = reference.snapshot().unwrap();
        for b in data.bytes() {
            reference.feed(&[b]);
        }
        let expected = reference.snapshot().unwrap();
        for cut in 0..=data.len() {
            let mut t = Terminal::restore(&start).unwrap();
            t.feed(&data.as_bytes()[..cut]);
            t.feed(&data.as_bytes()[cut..]);
            assert_eq!(t.parser.payload, code.as_bytes());
            assert_eq!(t.snapshot().unwrap(), expected, "SGR {code} at {cut}");
        }
    }
}

#[test]
fn editor_erasures_match_bytewise_input_including_wrap_and_margins() {
    for initial in [
        b"ab".as_slice(),
        b"abcdefgh",
        b"1\r\n2\r\n3\r\n4",
        b"\x1b[?45h12345678\x1b[2;1H",
        b"\x1b[?1045h123456",
        b"\x1b[?69h\x1b[2;5s\x1b[2;4H",
        b"\x1b[44m12\x1b[4h",
        b"\x1b]8;;https://example.org\x07ab",
        "12345界".as_bytes(),
    ] {
        for input in [b"\x08 \x08".as_slice(), b"\r\n\x1b[K", b"\x08 \x08\x1b[2b\r\n\x1b[KZ"] {
            let mut reference = Terminal::new(6, 3, 4).unwrap();
            reference.feed(initial);
            reference.take_dirty_rows();
            let start = reference.snapshot().unwrap();
            for &b in input {
                reference.feed(&[b]);
            }
            let expected = reference.snapshot().unwrap();
            for cut in 0..=input.len() {
                let mut t = Terminal::restore(&start).unwrap();
                assert_eq!(t.feed(&input[..cut]), cut);
                assert_eq!(t.feed(&input[cut..]), input.len() - cut);
                assert_eq!(t.snapshot().unwrap(), expected, "{initial:?} split at {cut}");
            }
        }
    }
}

#[test]
fn physical_key_routes_match_the_protocol_tables_for_every_code() {
    for code in 0..=u16::MAX {
        assert_eq!(wrap::simple_physical(code), wrap::simple_key(code) != 0);
        assert_eq!(wrap::system_physical(code), wrap::kitty_system(code) != 0);
        assert_eq!(wrap::operator_physical(code), wrap::kitty_operator(code) != 0);
        assert_eq!(wrap::navigation_physical(code), wrap::kitty_navigation(code) != 0);
        assert_eq!(wrap::modifier_physical(code), wrap::kitty_modifier(code) != 0);
        assert_eq!(wrap::horizontal_forward(code), matches!(code, 67 | 97));
        assert_eq!(wrap::absolute_column(code), matches!(code, 71 | 96));
        assert_eq!(wrap::tab_command(code), matches!(code, 73 | 90));
        assert_eq!(wrap::mode_burst(code), matches!(code, 104 | 108 | 114));
        assert_eq!(wrap::dcs_interruption(code), matches!(code, 24 | 26 | 27));
        assert_eq!(wrap::osc_terminator(code), matches!(code, 7 | 27));
        assert_eq!(wrap::alternate_mode(code), matches!(code, 47 | 1047 | 1049));
        assert_eq!(wrap::capability_length(code as u64), (1..=16).contains(&code) && code % 2 == 0);
    }
}

#[test]
fn resize_and_frame_contracts_reject_wrapping_indices() {
    for n in [0, 1, 2, 25, 26, u64::MAX - 1, u64::MAX] {
        for m in [0, 1, 2, 25, 26, u64::MAX - 1, u64::MAX] {
            assert_eq!(wrap::one_more_row(n, m), n.checked_add(1) == Some(m));
            assert_eq!(wrap::frame_number(n, m), (1..=m).contains(&n));
            assert_eq!(wrap::animation_running(n, m), n != 1 && m > 1);
        }
    }
    assert!(!wrap::full_region(0, u16::MAX, 0));
    assert!(wrap::full_region(0, u16::MAX - 1, u16::MAX));
    assert!(wrap::delete_layer(113, u32::MAX, u32::MAX));
    assert!(!wrap::delete_layer(113, u32::MAX, 0));
}

#[test]
fn hidden_screen_survives_repeated_switches_and_resize_checkpoints() {
    let mut t = Terminal::new(8, 5, 32).unwrap();
    t.feed(b"one\r\ntwo\r\nthree\r\nfour\r\nfive\r\n\x1b[>3u\x1b[?47h\x1b[HALT\x1b[>8u");
    for height in [4, 5, 6, 5, 4, 5] {
        assert!(t.resize(8, height));
        for alternate in [false, true] {
            let mut resumed = Terminal::restore(&t.snapshot().unwrap()).unwrap();
            for term in [&mut t, &mut resumed] {
                term.feed(if alternate { b"\x1b[?47h" } else { b"\x1b[?47l" });
                assert_eq!(term.is_alternate(), alternate);
                assert_eq!(term.keyboard_flags(), if alternate { 8 } else { 3 });
                assert_eq!(term.plain_text().starts_with("ALT"), alternate);
                assert_eq!(term.take_dirty_rows(), (0..height).collect::<Vec<_>>());
            }
            assert_eq!(resumed.snapshot(), t.snapshot());
        }
    }
}
