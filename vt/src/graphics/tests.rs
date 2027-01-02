use super::*;

fn chunk(out: &mut Vec<u8>, name: &[u8], bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(name);
    out.extend_from_slice(bytes);
    out.extend_from_slice(&png::crc(&out[start..]).to_be_bytes());
}

// A single uncompressed DEFLATE block keeps the fixtures readable.
fn stored(data: &[u8]) -> Vec<u8> {
    let mut bytes = vec![120, 1, 1];
    let n = data.len() as u16;
    bytes.extend_from_slice(&n.to_le_bytes());
    bytes.extend_from_slice(&(!n).to_le_bytes());
    bytes.extend_from_slice(data);
    let (mut a, mut b) = (1u32, 0u32);
    for &c in data {
        a = (a + c as u32) % 65521;
        b = (b + a) % 65521;
    }
    bytes.extend_from_slice(&(b << 16 | a).to_be_bytes());
    bytes
}

fn png(w: u8, h: u8, d: u8, kind: u8, interlace: u8, alpha: &[u8], raw: &[u8]) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(
        &mut out,
        b"IHDR",
        &[0, 0, 0, w, 0, 0, 0, h, d, kind, 0, 0, interlace],
    );
    chunk(&mut out, b"tEXt", b"test\0fixture");
    if kind == 3 {
        chunk(&mut out, b"PLTE", &[1, 2, 3, 4, 5, 6]);
    }
    if !alpha.is_empty() {
        chunk(&mut out, b"tRNS", alpha);
    }
    let stream = stored(raw);
    chunk(&mut out, b"IDAT", &stream[..3]);
    chunk(&mut out, b"IDAT", &stream[3..]);
    chunk(&mut out, b"IEND", b"");
    out
}

#[test]
fn png_formats_filters_and_adam7() {
    for (kind, d, alpha, raw, pixel) in [
        (0, 1, &[0, 1][..], &[0, 128][..], [255, 255, 255, 0]),
        (3, 2, &[22, 33], &[0, 64], [4, 5, 6, 33]),
        (4, 16, &[], &[0, 22, 0, 55, 0], [22, 22, 22, 55]),
        (2, 8, &[0, 1, 0, 2, 0, 3], &[0, 1, 2, 3], [1, 2, 3, 0]),
        (6, 8, &[], &[0, 1, 2, 3, 4], [1, 2, 3, 4]),
    ] {
        assert_eq!(
            Bitmap::from_png(&png(1, 1, d, kind, 1, alpha, raw), 4)
                .unwrap()
                .pixels(),
            pixel
        );
    }
    let data = png(2, 2, 8, 0, 1, &[], &[0, 10, 0, 20, 0, 30, 40]);
    assert_eq!(
        Bitmap::from_png(&data, 16)
            .unwrap()
            .pixels()
            .iter()
            .step_by(4)
            .copied()
            .collect::<Vec<_>>(),
        vec![10, 20, 30, 40]
    );
    let data = png(
        3,
        5,
        8,
        0,
        0,
        &[],
        &[0, 1, 2, 3, 1, 1, 1, 1, 2, 0, 0, 0, 3, 1, 1, 1, 4, 0, 1, 0],
    );
    let image = Bitmap::from_png(&data, 60).unwrap();
    assert_eq!(&image.pixels()[..12], &image.pixels()[12..24]);
    assert_eq!(&image.pixels()[..12], &image.pixels()[24..36]);
    let mut broken = data.clone();
    broken[30] ^= 1;
    for invalid in [
        broken,
        png(1, 1, 8, 5, 0, &[], &[]),
        png(1, 1, 8, 6, 2, &[], &[]),
        png(1, 1, 8, 6, 0, &[0], &[]),
        png(1, 1, 8, 0, 0, &[], &[5, 1]),
        png(1, 1, 8, 3, 0, &[], &[0, 3]),
    ] {
        assert!(Bitmap::from_png(&invalid, 60).is_none());
    }
    assert!(Bitmap::from_raw(0, 5, 4, &[], 0).is_none());
}

#[test]
fn sixel_planes_overprint_repeats_raster_and_limits() {
    let img = Bitmap::from_sixel(b"0;1q\"1;1;3;8#1;2;100;0;0!3@$#2;1;0;50;100A-\n#1@", 96).unwrap();
    assert_eq!((img.width(), img.height()), (3, 8));
    assert_eq!(&img.pixels()[8..16], &[255, 0, 0, 255, 0, 0, 255, 255]);
    assert_eq!(&img.pixels()[16..20], &[0; 4]);
    assert_eq!(&img.pixels()[72..76], &[255, 0, 0, 255]);
    assert_eq!(
        Bitmap::from_sixel(b"q?", 4).unwrap().pixels(),
        &[0, 0, 0, 255]
    );
    for h in [0, 60, 120, 180, 240, 300] {
        assert!(Bitmap::from_sixel(format!("q#1;1;{h};50;100~").as_bytes(), 24).is_some());
    }
    for data in [
        "q",
        "x",
        "q!",
        "q#256@",
        "q!2#",
        "q!16500~",
        "q#1;3;0;0;0@",
        "q#1;2;0;101;0@",
        "q!999999~",
        "q!40~",
        "q#1;2;3;4;5;6~",
        &format!("q{}@", "-".repeat(2732)),
    ] {
        assert!(Bitmap::from_sixel(data.as_bytes(), 24).is_none(), "{data}");
    }
}

fn send(t: &mut Terminal, s: &str) {
    let data = format!("\x1b_G{s}\x1b\\");
    assert_eq!(t.feed(data.as_bytes()), data.len());
}
fn term(limit: usize) -> Terminal {
    let mut t = Terminal::new(8, 4, 4).unwrap();
    t.resize_with_pixels(8, 4, 2, 2);
    t.set_image_limit(limit);
    t
}
fn restore(t: &mut Terminal) {
    let bytes = t.snapshot().unwrap();
    *t = Terminal::restore(&bytes).unwrap();
    assert_eq!(bytes, t.snapshot().unwrap());
}

#[test]
fn kitty_defers_inferred_cells_until_both_metrics_are_known() {
    for size in ["", ",c=2", ",r=2"] {
        let mut t = Terminal::new(8, 4, 4).unwrap();
        t.set_image_limit(1024);
        t.feed(b"abc");
        send(&mut t, &format!("a=T,i=1,f=24,s=1,v=1,X=9,Y=2{size};/wAA"));
        assert_eq!((t.cursor().x, t.cursor().y), (3, 0));
        restore(&mut t);
        let d = t.placements().remove(0);
        assert_eq!((d.columns, d.rows, d.visible), (0, 0, false));
        assert_eq!((d.offset_x, d.offset_y), (9, 2));
        let expected = if size.is_empty() { (1, 1) } else { (0, 0) };
        assert_eq!((d.width, d.height), expected);
        assert!(t.resize_with_pixels(8, 4, 8, 0));
        assert!(!t.placements()[0].visible);
        assert!(t.resize_with_pixels(8, 4, 8, 16));
        let d = t.placements().remove(0);
        assert!(d.visible);
        assert_eq!((d.offset_x, d.offset_y), (9, 2));
        assert_eq!((d.col, d.row), (3, 0));
        assert_eq!((t.cursor().x, t.cursor().y), (3, 0));
    }
}

#[test]
fn explicit_kitty_cells_move_the_cursor_before_pixels_are_known() {
    let mut t = Terminal::new(8, 4, 4).unwrap();
    t.set_image_limit(1024);
    t.resize(8, 4);
    send(&mut t, "a=T,i=1,f=24,s=1,v=1,c=2,r=3;/wAA");
    restore(&mut t);
    assert_eq!((t.cursor().x, t.cursor().y), (2, 2));
    let d = t.placements().remove(0);
    assert_eq!((d.columns, d.rows, d.visible), (2, 3, true));
    assert_eq!((d.width, d.height), (0, 0));
    let mut pixels = [0; 4];
    assert!(t.paint_images(1, 1, &mut pixels, -1..=1));
    assert_eq!(pixels, [0; 4]);
    assert!(t.resize_with_pixels(8, 4, 8, 16));
    assert!(t.paint_images(1, 1, &mut pixels, -1..=1));
    assert_eq!(pixels, [255, 0, 0, 255]);
}

#[test]
fn kitty_chunks_restore_and_composite() {
    let mut t = term(1024);
    send(&mut t, "a=T,i=2,p=7,z=-5,s=2,v=1,f=24,m=1;/wAA");
    assert!(t.take_events().is_empty());
    restore(&mut t);
    send(&mut t, "m=0,q=1;AP8A");
    assert!(t.take_events().is_empty());
    assert_eq!(
        t.image(2).unwrap().pixels(),
        [255, 0, 0, 255, 0, 255, 0, 255]
    );
    t.feed(b"\r");
    send(&mut t, "a=T,i=3,f=32,s=1,v=1;AAD/gA==");
    assert_eq!(
        t.take_events(),
        vec![crate::Event::PtyWrite(b"\x1b_Gi=3;OK\x1b\\".to_vec())]
    );
    restore(&mut t);
    assert_eq!(t.placements()[0].z, -5);
    let mut pixels = [0; 8];
    assert!(!t.paint_images(3, 1, &mut pixels, -5..=0));
    assert!(t.paint_images(2, 1, &mut pixels, -5..=0));
    assert_eq!(pixels, [127, 0, 128, 255, 0, 255, 0, 255]);
    blend(&mut [0; 4], &[0; 4]);
    t.feed(b"\x1b[?1049h");
    assert!(t.image(2).is_none());
    t.feed(b"\x1bP0;1q#1;2;100;0;0@\x1b\\");
    assert_eq!(t.placements().len(), 1);
    restore(&mut t);
    t.feed(b"\x1b[?1049l");
    assert_eq!(t.placements().len(), 2);
    let len = t.snapshot().unwrap().len();
    assert!(t.snapshot_with_limit(len - 90).is_err());
    t.feed(b"\x1bc");
    assert!(t.placements().is_empty());
    send(&mut t, "i=3,s=1,v=1;AQIDBA==");
    assert!(t.image(3).is_some());
}

#[test]
fn placements_follow_reflow_history_and_screen_coordinates() {
    let mut t = term(64);
    t.feed(b"abcdefghXYZ");
    send(&mut t, "a=T,i=1,f=24,s=1,v=1,C=1,c=2,X=1;AQID");
    assert_eq!(t.placements()[0].col, 3);
    t.feed(b"Z");
    t.resize(6, 4);
    let d = t.placements().remove(0);
    assert_eq!((d.col, d.row, d.width, d.height), (5, 1, 3, 3));
    t.feed(b"\x1b[4;1H\n\n");
    let d = t.placements().remove(0);
    assert_eq!(d.row, -1);
    assert!(d.visible);
    t.feed(b"\n\n\n\n\n");
    assert!(!t.placements()[0].visible);
    send(&mut t, "a=p,i=1,p=4,U=1");
    send(&mut t, "a=p,i=1,p=5,r=1,C=1");
    send(&mut t, "a=p,i=1,p=6,P=1,Q=5,H=1,V=-1");
    let d = t.placements().pop().unwrap();
    assert_eq!((d.col, d.row), (1, 2));
    send(&mut t, "a=p,i=1,p=6,U=1,P=1");
    send(&mut t, "a=p,i=1,p=6,P=9");
    send(&mut t, "a=p,i=1,p=5,X=0,r=2,c=2");
    assert_eq!(t.placements().len(), 3);
    send(&mut t, "a=p,i=1,p=8,c=8");
    assert_eq!(t.cursor.x, 0);
}

#[test]
fn delete_selectors_storage_eviction_and_bad_transfers() {
    let mut t = term(8);
    for selector in [
        "x,x=1",
        "y,y=1",
        "c",
        "q,x=1,y=1,z=3",
        "z,z=3",
        "r,x=1,y=5",
        "p,x=1,y=1",
        "i,i=3,p=4",
        "a",
    ] {
        send(&mut t, "a=T,i=3,s=1,v=1,p=4,C=1,z=3;AQIDBA==");
        send(&mut t, &format!("a=d,d={selector}"));
        assert!(t.placements().is_empty(), "{selector}");
        assert!(t.image(3).is_some());
    }
    send(&mut t, "a=d,d=R,x=1,y=4");
    assert!(t.image(3).is_none());
    send(&mut t, "I=5,s=1,v=1;AQIDBA==");
    send(&mut t, "a=p,I=5,C=1");
    send(&mut t, "a=d,d=N,I=5");
    assert!(t.image(1).is_none());
    for i in 1..=3 {
        send(&mut t, &format!("i={i},s=1,v=1;AQIDBA=="));
    }
    assert!(t.image(1).is_none());
    send(&mut t, "a=d,d=A");
    assert!(t.image(2).is_some());
    t.take_events();
    for invalid in [
        "a=q,i=1",
        "a=p,i=1",
        "a=t,i=1,t=f",
        "a=t,i=1,f=9",
        "a=t,i=1,o=z,s=1,v=1;AQID",
        "i=1,f=100;AQID",
        "i=1,I=5",
        "i=1,s=1,v=1;AA==",
        "i=1,s=1,v=1,o=x",
        "i=1,s=3,v=1",
    ] {
        send(&mut t, invalid);
        assert!(
            matches!(t.take_events().as_slice(), [crate::Event::PtyWrite(_)]),
            "{invalid}"
        );
    }
    send(&mut t, "a=q,i=1,f=24,s=1,v=1;AQID");
    assert!(t.image(1).is_none());
    t.take_events();
    for s in ["bad", "a=x", "1=4", "a=q,i=1,q=2", "t=f", "a=d,d=j", ""] {
        send(&mut t, s);
    }
    t.raster_packet(crate::Graphics::Overflow, &[]);
    assert!(t.take_events().is_empty());
    t.set_image_limit(0);
    assert!(t.placements().is_empty());
}

#[test]
fn image_limits_and_checked_snapshot_fields() {
    let mut t = term(4);
    send(&mut t, "a=T,i=1,f=24,s=1,v=1,C=1;AQID");
    send(&mut t, "a=T,i=2,f=24,s=1,v=1,C=1;BAUG");
    assert!(t.image(1).is_none());
    let mut data = Vec::new();
    crate::clipboard::encode(&stored(&[1, 2, 3]), &mut data);
    send(
        &mut t,
        &format!(
            "a=T,i=4,f=24,o=z,s=1,v=1,h=1,w=1,C=1;{}",
            String::from_utf8(data).unwrap()
        ),
    );
    assert_eq!(t.image(4).unwrap().pixels(), [1, 2, 3, 255]);
    send(&mut t, "a=d,d=I,i=2");
    send(&mut t, "a=d,d=I,i=4,p=3");
    send(&mut t, "a=d,d=Z,z=12");
    send(&mut t, "a=d,d=j");
    send(&mut t, "a=q,i=2,t=s");
    send(&mut t, "a=p,i=4,x=5");
    send(&mut t, "a=p,i=4,c=1200000000");
    send(&mut t, "a=d,d=i,i=4");
    send(&mut t, "a=p,i=4,C=1");
    assert!(t.paint_images(1, 1, &mut [0; 4], 10..=20));
    let image = t.snapshot().unwrap();
    // Include the original image store even when the placement table,
    // loop counters, and Sixel palette follow it in version 5.
    assert_eq!(image[8], 5);
    for i in image.len() - (130 + 768 + 4 + 16)..image.len() - 8 {
        for v in [0, 255] {
            let mut damaged = image[..image.len() - 8].to_vec();
            damaged[i] = v;
            damaged.extend_from_slice(&crate::snapshot::checksum(&damaged).to_le_bytes());
            if let Ok(restored) = Terminal::restore(&damaged) {
                assert_eq!(restored.snapshot().unwrap(), damaged);
            }
        }
    }
    send(&mut t, "a=d,d=Z,z=0");
    assert!(t.image(4).is_none());
    send(&mut t, "a=t,i=1,s=1,v=1;AQIDBA==");
    send(&mut t, "a=t,I=99,s=1,v=1;AQIDBA==");
    assert!(t.image(2).is_some());
}

#[test]
fn animation_frames_compose_pause_and_resume() {
    let mut t = term(16);
    send(&mut t, "a=T,C=1,i=7,s=2,v=1,f=24;/wAAAP8A");
    assert!(!t.tick_images(10));
    for invalid in [
        "a=f,i=7,s=3,v=1,f=24;AQIDBAUGBwgJ",
        "a=f,i=7,c=5,s=1,v=1,f=24;AQID",
    ] {
        send(&mut t, invalid);
    }
    send(&mut t, "a=f,i=7,c=1,z=10,s=1,v=1;AAD//w==");
    send(&mut t, "a=f,i=7,r=2,X=1,x=1,s=1,v=1;//////////8=");
    send(&mut t, "a=f,i=7,r=2,X=1,x=1,s=1,v=1;/////w==");
    send(&mut t, "a=f,i=7,s=1,v=1;AAAAAA==");
    send(&mut t, "a=a,i=7,s=3,v=1,r=1,z=40");
    assert!(!t.tick_images(39));
    restore(&mut t);
    assert!(t.tick_images(1));
    assert_eq!(
        t.image(7).unwrap().pixels(),
        [0, 0, 255, 255, 255, 255, 255, 255]
    );
    assert!(t.tick_images(10));
    send(&mut t, "a=a,i=7,s=2,c=2");
    assert!(!t.tick_images(340));
    send(&mut t, "a=c,i=7,r=2,c=1,w=1,C=1");
    send(&mut t, "a=a,i=7,c=1,r=1,z=10,v=3,s=3");
    assert_eq!(&t.image(7).unwrap().pixels()[..4], &[0, 0, 255, 255]);
    assert!(t.tick_images(u32::MAX));
    assert_eq!(t.bank().unwrap().images[0].current, 1);
    assert!(t.tick_images(10));
    assert!(t.tick_images(10));
    assert!(!t.tick_images(10));
    for invalid in [
        "r=4,c=1",
        "r=1,c=4",
        "r=2,c=2",
        "r=1,c=2,X=2",
        "r=1,c=2,x=2",
    ] {
        send(&mut t, &format!("a=c,i=7,{invalid}"));
    }
    send(&mut t, "a=a,i=7,s=3,r=1,z=-1,v=1");
    send(&mut t, "a=a,i=7,r=2,z=-1");
    assert!(!t.tick_images(20));
    send(&mut t, "a=d,d=f,i=7,r=1");
    send(&mut t, "a=d,d=F,i=7");
    send(&mut t, "a=a,i=7,c=1");
    assert!(t.image(7).is_none());
    send(&mut t, "i=2,s=1,v=1;AQIDBA==");
    send(&mut t, "a=f,i=2,s=1,v=1;AQIDBA==");
    send(&mut t, "a=d,d=f,i=2");
    t.set_image_limit(0);
    assert!(!t.tick_images(10));
}

#[test]
fn deleting_frames_preserves_or_restarts_the_display_interval() {
    for (frame, pixel, delay) in [(0, 2, 9), (1, 2, 9), (2, 1, 9), (3, 2, 13), (99, 2, 13)] {
        let mut t = term(16);
        send(&mut t, "a=T,C=1,i=7,s=1,v=1;AQAA/w==");
        send(&mut t, "a=f,i=7,s=1,v=1,z=13;AgAA/w==");
        send(&mut t, "a=f,i=7,s=1,v=1,z=13;AwAA/w==");
        send(&mut t, "a=a,i=7,s=3,r=1,z=13");
        assert!(t.tick_images(13));
        assert!(!t.tick_images(4));
        restore(&mut t);
        send(&mut t, &format!("a=d,d=f,i=7,r={frame}"));
        assert_eq!(t.image(7).unwrap().pixels()[0], pixel);
        assert_eq!(t.tick_images_with_delay(0), (false, Some(delay)));
    }
}

#[test]
fn virtual_placement_inherits_columns_and_high_id() {
    let mut t = term(64);
    t.resize_with_pixels(8, 4, 1, 1);
    send(&mut t, "a=T,i=7,U=1,c=2,r=1,f=24,s=2,v=1;/wAAAP8A");
    t.feed("\x1b[38;2;0;0;7m\u{10eeee}\u{305}\u{305}\u{10eeee}".as_bytes());
    restore(&mut t);
    let mut pixels = [0; 8];
    assert!(t.paint_images(2, 1, &mut pixels, 0..=0));
    assert_eq!(pixels, [255, 0, 0, 255, 0, 255, 0, 255]);
    send(
        &mut t,
        "a=T,i=16777223,U=1,p=3,c=2,r=1,f=24,s=2,v=1;/wAAAP8A",
    );
    t.feed(
        "\r\n\x1b[38;5;7;58;5;3m\u{10eeee}\u{305}\u{305}\u{30d}\u{10eeee}\u{10eeee} \u{10eeee}"
            .as_bytes(),
    );
    let tiles = t.image_tiles();
    assert_eq!(tiles.len(), 4);
    assert_eq!(tiles[3].image, 16777223);
    assert_eq!(tiles[3].clip, Some((1, 1)));
}

#[test]
fn resetting_banks_releases_hidden_pins_and_discards_oversized_packets() {
    let mut t = term(64);
    send(&mut t, "a=T,i=7,s=1,v=1,C=1;YWJjZA==");
    t.feed(b"\x1b[2K");
    assert!(t.placements()[0].visible);
    t.feed(b"\x1b[?47h");
    t.set_image_limit(32);
    t.feed(b"\x1b[?47l\x1b[4;1H");
    send(&mut t, "a=T,i=7,s=1,v=1,C=1;YWJjZA==");
    assert_eq!(t.placements()[0].row, 3);
    t.feed(b"\n\n\n\n\x1b[3J");
    assert!(t.placements().is_empty());
    t.feed(b"\x1b[2J");
    assert!(t.image(7).is_none());
    t.feed(b"\x1b_G");
    t.feed(&vec![b'a'; 5000]);
    t.take_events();
    t.set_graphics_host(true);
    restore(&mut t);
    t.feed(b"\x1b\\");
    assert_eq!(
        t.take_events(),
        vec![crate::Event::Graphics(crate::Graphics::Overflow)]
    );
}

#[test]
fn direct_kitty_dispatches_once_before_the_final_backslash() {
    let mut t = term(32);
    let packet = b"\x1b[4;1H\x1b_Ga=T,i=1,t=d,s=1,v=1,r=2,c=1;UkdCQQ==\x1b";
    assert_eq!(t.feed_with_history(packet), (packet.len(), Some(1)));
    assert_eq!(t.image(1).unwrap().pixels(), b"RGBA");
    assert_eq!(t.placements().len(), 1);
    restore(&mut t);
    assert_eq!(t.feed_with_history(b"\\"), (1, Some(0)));
    assert_eq!(t.placements().len(), 1);
    assert_eq!(t.take_events(), vec![crate::Event::PtyWrite(b"\x1b_Gi=1;OK\x1b\\".to_vec())]);

    t.feed(b"\x1b_Ga=d,d=I,i=1\x1b");
    assert!(t.image(1).is_none());
    restore(&mut t);
    t.feed(b"\\");
    assert!(t.placements().is_empty());
    assert!(t.take_events().is_empty());
}

#[test]
fn image_placement_counts_scroll_at_packet_terminator() {
    let mut t = term(32);
    let sources = [Source {
        medium: Medium::File,
        name: b"img",
        bytes: b"RGBA",
    }];
    let data = b"\x1b[4;1H\x1b_Ga=T,i=1,t=f,s=1,v=1,r=2,c=1;aW1n\x1b";
    assert_eq!(t.feed_with_history(data), (data.len(), Some(0)));
    assert_eq!(t.feed_with_images_and_history(b"\\", &sources), (1, Some(1)));
    assert_eq!(t.history().len(), 1);
    assert_eq!(t.image(1).unwrap().pixels(), b"RGBA");
}

#[test]
fn indirect_images_require_explicit_per_call_sources() {
    let mut t = term(32);
    for (tag, medium) in [
        ('f', Medium::File),
        ('t', Medium::TemporaryFile),
        ('s', Medium::SharedMemory),
    ] {
        let sources = [Source {
            medium,
            name: b"img",
            bytes: b"_RGBA_",
        }];
        let wire = format!("\x1b_Ga=t,i=1,t={tag},O=1,S=4,s=1,v=1;aW1n\x1b\\");
        t.feed(wire.as_bytes());
        assert!(t.image(1).is_none());
        t.feed(&wire.as_bytes()[..wire.len() - 1]);
        restore(&mut t);
        assert_eq!(t.feed_with_images(b"\\", &sources), 1);
        assert_eq!(t.image(1).unwrap().pixels(), b"RGBA");
        send(&mut t, "a=d,d=I,i=1");
        for (size, offset) in [(0, 0), (4, 3), (1, 99)] {
            let data = format!("\x1b_Ga=t,i=1,t={tag},O={offset},S={size},s=1,v=1;aW1n\x1b\\");
            t.feed_with_images(data.as_bytes(), &sources);
            assert!(t.image(1).is_none());
        }
    }
}

#[test]
fn enforce_image_and_placement_caps_before_copying() {
    // Paeth must select the diagonal when the two neighbors straddle it.
    let data = png(2, 2, 8, 0, 0, &[], &[0, 50, 100, 4, 206, 1]);
    assert_eq!(Bitmap::from_png(&data, 16).unwrap().pixels()[12], 51);
    let mut t = term(64);
    let mut large = vec![0; MAX_BYTES + 1];
    assert!(Bitmap::from_png(&large, 64).is_none());
    let wire = b"\x1b_Ga=q,t=f,i=7;aW1n\x1b\\";
    t.feed_with_images(
        wire,
        &[Source {
            medium: Medium::File,
            name: b"img",
            bytes: &large,
        }],
    );
    send(&mut t, "a=q,i=1,t=x");
    large.pop();
    t.rasters.as_mut().unwrap().data.banks[0].pending = Some((Command::default(), large));
    send(&mut t, "m=0;AQID");
    assert!(t.rasters.as_ref().unwrap().data.banks[0].pending.is_none());
    send(&mut t, "a=T,i=7,s=1,v=1,U=1;YWJjZA==");
    send(&mut t, "a=d,i=7,d=f,r=99");
    t.feed("\x1b[38;5;7m\u{10eeee}\u{305}\u{305}\u{a8e6}".as_bytes());
    assert!(t.image_tiles().is_empty());
    let bank = &mut t.rasters.as_mut().unwrap().data.banks[0];
    bank.placements.resize_with(4096, || kitty::Placement {
        internal: 0,
        parent_internal: 0,
        image: 7,
        pin: 0,
        cmd: Command::default(),
    });
    t.take_events();
    send(&mut t, "a=p,i=7");
    assert_eq!(
        t.take_events(),
        vec![crate::Event::PtyWrite(
            b"\x1b_Gi=7;EINVAL: dimensions too large\x1b\\".to_vec()
        )]
    );
}

#[test]
fn sixel_palette_checkpoint_and_pixel_aspect() {
    let mut t = term(128);
    assert_eq!(t.snapshot().unwrap()[8], 2);
    t.feed(b"\x1bP0;1q#4;2;100;0;0@\x1b\\");
    assert_eq!(t.snapshot().unwrap()[8], 3);
    restore(&mut t);
    let bank = &t.rasters.as_ref().unwrap().data.banks[0];
    assert_eq!(bank.image(1).unwrap().frames[0].1, 40);
    t.feed(b"\x1bP0;1q#4;2;0;100;0!300@\x1b\\\x1bP0;1q#4@\x1b\\");
    assert_eq!(t.image(2).unwrap().pixels(), [255, 0, 0, 255]);
    t.feed(b"\x1bc");
    assert_eq!(t.snapshot().unwrap()[8], 2);
    let mut decoder = SixelDecoder::default();
    for (macro_id, rows) in [(0, 2), (2, 5), (3, 3), (7, 1)] {
        let image = decoder
            .decode(format!("{macro_id}q@").as_bytes(), 32, true)
            .unwrap();
        assert_eq!(image.height(), rows);
    }
    let data = b"q\"3;2;1;2#2@";
    assert!(decoder.decode(data, 8, true).is_none());
    let img = decoder.decode(data, 12, true).unwrap();
    assert_eq!(
        img.pixels(),
        [204, 33, 33, 255, 204, 33, 33, 255, 0, 0, 0, 255]
    );
}

#[test]
fn relative_chains_are_stable_acyclic_and_bounded() {
    let mut t = term(128);
    send(&mut t, "a=T,i=1,p=3,C=1,s=1,v=1;YWJjZA==");
    t.feed(b"\x1b[2;2H");
    send(&mut t, "a=p,i=1,p=2,C=1");
    send(&mut t, "a=T,i=2,p=1,P=1,H=1,s=1,v=1;YWJjZA==");
    send(&mut t, "a=p,i=1,p=1,C=1");
    t.feed(b"\x1b[3;3H");
    send(&mut t, "a=p,i=1,p=2,C=1");
    restore(&mut t);
    let d = t.placements().into_iter().find(|d| d.image == 2).unwrap();
    assert_eq!((d.col, d.row), (3, 2));
    t.take_events();
    for (fields, code) in [
        ("P=1,Q=2", "EINVAL"),
        ("P=2,Q=1", "ECYCLE"),
        ("P=1,Q=9", "ENOPARENT"),
        ("P=99", "ENOPARENT"),
    ] {
        send(&mut t, &format!("a=p,i=1,p=2,{fields}"));
        let crate::Event::PtyWrite(bytes) = t.take_events().pop().unwrap() else {
            panic!()
        };
        assert!(String::from_utf8(bytes).unwrap().contains(code));
    }
    for i in 3..=10 {
        send(
            &mut t,
            &format!("a=T,i={i},p=1,P={},V=1,s=1,v=1;YWJjZA==", i - 1),
        );
    }
    let crate::Event::PtyWrite(bytes) = t.take_events().pop().unwrap() else {
        panic!()
    };
    assert!(String::from_utf8(bytes).unwrap().contains("ETOODEEP"));
    assert!(t.placements().iter().any(|d| d.image == 3 && d.row == 3));
    send(&mut t, "a=d,d=I,i=1,p=2");
    assert!(t.image(1).is_some() && t.image(9).is_none());
    send(&mut t, "a=T,i=1,U=1,p=1,c=2,r=1,s=1,v=1;YWJjZA==");
    send(&mut t, "a=T,i=2,p=4,P=1,Q=1,H=1,s=1,v=1;YWJjZA==");
    assert!(!t.placements()[1].visible);
    t.feed("\x1b[38;5;1m\u{10eeee}".as_bytes());
    let d = t.placements().pop().unwrap();
    assert_eq!((d.col, d.row, d.visible), (3, 2, true));
    send(&mut t, "a=d,d=A");
    assert_eq!(t.placements().len(), 2);
    send(&mut t, "a=t,i=1,s=1,v=1;YWJjZA==");
    assert!(t.placements().is_empty());
    assert!(t.image(2).is_none());
}

#[test]
fn incremental_surface_clears_old_damage_and_replays_translucent_layers() {
    let mut t = term(128);
    assert!(ImageSurface::new(0, 8).is_none());
    let mut surface = ImageSurface::new(16, 8).unwrap();
    assert_eq!(surface.dimensions(), (16, 8));
    let full = Rect {
        x: 0,
        y: 0,
        width: 16,
        height: 8,
    };
    let mut background = [0; 512];
    let check = |surface: &mut ImageSurface, t: &Terminal, range: std::ops::RangeInclusive<i32>| {
        let damage = surface.repaint(t, range.clone()).to_vec();
        let mut pixels = [0; 512];
        assert!(t.paint_images(16, 8, &mut pixels, range.clone()));
        assert_eq!(surface.pixels(), pixels);
        assert!(surface.repaint(t, range).is_empty());
        damage
    };
    assert_eq!(check(&mut surface, &t, -1..=2), [full]);
    send(&mut t, "a=T,i=1,p=1,C=1,z=-1,c=8,r=4,s=1,v=1;/wAAgA==");
    assert_eq!(check(&mut surface, &t, -1..=2), [full]);
    background.copy_from_slice(surface.pixels());
    send(&mut t, "a=T,i=2,p=1,C=1,c=2,r=2,s=1,v=1;AP8AgA==");
    let small = Rect {
        x: 0,
        y: 0,
        width: 4,
        height: 4,
    };
    assert_eq!(check(&mut surface, &t, -1..=2), [small]);
    send(&mut t, "a=f,i=2,r=1,X=1,s=1,v=1;AAD/gA==");
    assert_eq!(check(&mut surface, &t, -1..=2), [small]);
    send(&mut t, "a=f,i=2,s=1,v=1;AP8AgA==");
    send(&mut t, "a=a,i=2,s=3");
    assert!(t.tick_images(40));
    assert_eq!(check(&mut surface, &t, -1..=2), [small]);
    t.feed(b"\x1b[2;2H");
    send(&mut t, "a=p,i=2,p=1,C=1,c=2,r=2");
    assert_eq!(
        check(&mut surface, &t, -1..=2),
        [Rect {
            x: 0,
            y: 0,
            width: 6,
            height: 6
        }]
    );
    t.feed(b"\x1b[4;8H");
    send(&mut t, "a=p,i=2,p=1,C=1,c=2,r=2");
    assert_eq!(check(&mut surface, &t, -1..=2).len(), 2);
    assert_eq!(check(&mut surface, &t, -1..=-1).len(), 1);
    assert_eq!(surface.pixels(), background);
    restore(&mut t);
    assert_eq!(check(&mut surface, &t, -1..=2), [full]);
    t.feed(b"\x1b[?47h");
    check(&mut surface, &t, -1..=2);
    assert_eq!(surface.pixels(), [0; 512]);
    t.feed(b"\x1b[?47l");
    check(&mut surface, &t, -1..=2);
    send(&mut t, "a=d,d=I,i=2");
    check(&mut surface, &t, -1..=2);
    assert_eq!(surface.pixels(), background);
}

#[test]
fn surface_bounds_fragmentation_and_changes_to_separated_layers() {
    let mut t = term(4096);
    t.resize_with_pixels(80, 1, 1, 1);
    let mut surface = ImageSurface::new(70, 1).unwrap();
    surface.repaint(&t, 0..=2);
    for id in 1..=75 {
        send(&mut t, &format!("a=T,i={id},s=1,v=1;AAAA/w=="));
    }
    assert_eq!(
        surface.repaint(&t, 0..=2),
        [Rect {
            x: 0,
            y: 0,
            width: 70,
            height: 1
        }]
    );
    for id in [1, 70] {
        send(&mut t, &format!("a=f,r=1,i={id},s=1,v=1;/wAA/w=="));
    }
    assert_eq!(surface.repaint(&t, 0..=2).len(), 2);
    assert!(surface.repaint(&t, 0..=2).is_empty());
}

#[test]
fn implicit_ids_and_empty_crops_survive_checkpoints() {
    let mut t = term(128);
    send(&mut t, "i=2147483647,s=1,v=1;YWJjZA==");
    send(&mut t, "a=T,s=1,v=1,C=1;YWJjZA==");
    assert_eq!(t.placements()[0].image, 2147483648);
    send(&mut t, "a=T,i=7,C=1,s=1,v=1,c=1,y=1;YWJjZA==");
    send(&mut t, "a=p,i=7,C=1,r=1,c=2,x=3");
    send(&mut t, "a=p,i=7,C=1,r=1,y=1");
    restore(&mut t);
    assert_eq!(t.placements()[3].width, 0);
    let mut pixels = [0; 8];
    assert!(t.paint_images(2, 1, &mut pixels, 0..=0));
    assert_eq!(&pixels[..4], b"abcd");
    send(&mut t, "a=t,i=7,s=2,v=1,m=1;YWJjZA==");
    assert!(t.image(7).is_none());
    assert_eq!(t.placements().len(), 1);
    restore(&mut t);
    send(&mut t, "m=0;YWJjZA==");
    assert_eq!(t.image(7).unwrap().pixels(), b"abcdabcd");
}

#[test]
fn accounting_separates_staged_transfers_frames_and_screens() {
    let mut t = term(8);
    send(&mut t, "a=T,i=3,C=1,s=1,v=1;YWJjZA==");
    send(&mut t, "a=f,i=3,s=1,v=1;YWJjZA==");
    send(&mut t, "a=t,i=4,m=1,s=2,v=1;YWJjZA==");
    assert_eq!(
        t.image_usage().unwrap(),
        ImageUsage {
            limit: 8,
            decoded_bytes: 8,
            pending_bytes: 4,
            images: 1,
            frames: 2,
            placements: 1
        }
    );
    t.feed(b"\x1b[?47h");
    assert_eq!(t.image_usage().unwrap().decoded_bytes, 0);
    t.feed(b"\x1b[?47l");
    send(&mut t, "m=0;YWJjZA==");
    let usage = t.image_usage().unwrap();
    assert_eq!(
        (usage.frames, usage.placements, usage.pending_bytes),
        (1, 0, 0)
    );
    t.set_image_limit(0);
    assert!(t.image_usage().is_none());
}

#[test]
fn direct_placements_keep_stable_order_across_parent_changes() {
    let mut t = term(128);
    for (id, z) in [(1, 1), (2, -1), (3, 1)] {
        send(&mut t, &format!("a=T,i={id},p=1,C=1,z={z},s=1,v=1;YWJjZA=="));
    }
    let direct = t.placements();
    assert_eq!(direct.iter().map(|d| d.image).collect::<Vec<_>>(), [2, 1, 3]);
    assert_eq!(t.image_tiles(), direct);
    send(&mut t, "a=p,i=2,p=2,P=1,Q=1,H=1");
    let relative = t.image_tiles();
    assert_eq!(relative.len(), 4);
    assert!(relative.iter().any(|d| d.image == 2 && d.placement == 2 && d.col == 1));
    send(&mut t, "a=d,d=i,i=2,p=2");
    assert_eq!(t.image_tiles(), direct);
}

#[test]
fn animation_waits_for_placement_and_skips_a_gapless_root() {
    let mut t = term(128);
    send(&mut t, "a=t,i=7,s=1,v=1;AQIDBA==");
    send(&mut t, "a=f,i=7,s=1,v=1,z=10;/////w==");
    send(&mut t, "a=a,i=7,s=3,v=1");
    assert!(!t.tick_images(1));
    assert_eq!(t.image(7).unwrap().pixels(), [1, 2, 3, 4]);
    send(&mut t, "a=p,i=7,C=1");
    assert!(t.tick_images(0));
    assert_eq!(t.image(7).unwrap().pixels(), [255; 4]);
    assert!(!t.tick_images(10));
    send(&mut t, "a=a,i=7,r=1,z=5");
    assert!(!t.tick_images(8));
    send(&mut t, "a=f,i=7,r=2,s=1,v=1;/////w==");
    assert!(!t.tick_images(2));
    assert!(t.tick_images(8));
    send(&mut t, "a=a,i=7,r=1,z=-1");
    send(&mut t, "a=a,i=7,r=2,z=-1");
    let stopped = t.snapshot().unwrap();
    assert!(!t.tick_images(300));
    assert_eq!(stopped, t.snapshot().unwrap());
}

#[test]
fn schedule_the_earliest_placed_animation() {
    let mut t = term(128);
    assert_eq!(t.tick_images_with_delay(0), (false, None));
    for (id, gap) in [(1, 30), (2, 20)] {
        send(&mut t, &format!("a=T,i={id},C=1,s=1,v=1;AQIDBA=="));
        send(&mut t, &format!("a=f,i={id},s=1,v=1,z=10;/////w=="));
        send(&mut t, &format!("a=a,i={id},r=1,z={gap},s=3,v=1"));
    }
    assert_eq!(t.tick_images_with_delay(5), (false, Some(15)));
    send(&mut t, "a=a,i=2,c=1");
    assert_eq!(t.tick_images_with_delay(0), (false, Some(15)));
    send(&mut t, "a=a,i=2,s=1");
    assert_eq!(t.tick_images_with_delay(1), (false, Some(24)));
    send(&mut t, "a=a,i=2,s=3");
    assert_eq!(t.tick_images_with_delay(0), (false, Some(20)));
    restore(&mut t);
    assert_eq!(t.tick_images_with_delay(20), (true, Some(4)));
    assert_eq!(t.tick_images_with_delay(4), (true, Some(6)));
    send(&mut t, "a=a,i=1,s=1");
    send(&mut t, "a=a,i=2,s=1");
    assert_eq!(t.tick_images_with_delay(7), (false, None));
}

#[test]
fn persist_completed_loops_until_a_playback_state_command() {
    let mut t = term(128);
    send(&mut t, "a=T,i=7,C=1,s=1,v=1;AQIDBA==");
    send(&mut t, "a=f,i=7,s=1,v=1,z=10;/////w==");
    send(&mut t, "a=a,i=7,r=1,z=10,s=3,v=3");
    assert_eq!(t.snapshot_version(), 2);
    assert!(t.tick_images(10));
    assert!(t.tick_images(10));
    assert_eq!(t.snapshot_version(), 4);
    assert_eq!(t.snapshot_for_reader(3, 65536), Err(crate::SnapshotError::UnsupportedVersion));
    let bytes = t.snapshot_for_reader(4, 65536).unwrap();
    let mut t = Terminal::restore(&bytes).unwrap();
    assert_eq!(t.snapshot().unwrap(), bytes);
    assert!(t.tick_images(10));
    assert_eq!(t.tick_images_with_delay(10), (false, None));
    restore(&mut t);
    send(&mut t, "a=a,i=7,c=1");
    assert_eq!(t.tick_images_with_delay(0), (false, None));
    send(&mut t, "a=a,i=7,v=4");
    assert_eq!(t.tick_images_with_delay(0), (false, Some(10)));
    assert!(t.tick_images(10));
    assert_eq!(t.tick_images_with_delay(10), (false, None));
    send(&mut t, "a=a,i=7,s=3");
    assert_eq!(t.snapshot_version(), 2);
    assert_eq!(t.tick_images_with_delay(0), (true, Some(10)));
}

#[test]
fn shared_pins_survive_a_changed_middle_layer() {
    let mut t = term(128);
    let mut surface = ImageSurface::new(16, 8).unwrap();
    for id in 1..=3 {
        send(&mut t, &format!("a=T,i={id},p=1,C=1,s=1,v=1;AQIDBA=="));
    }
    let check = |surface: &mut ImageSurface, t: &Terminal| {
        assert!(!surface.repaint(t, 0..=0).is_empty());
        let mut expected = [0; 512];
        assert!(t.paint_images(16, 8, &mut expected, 0..=0));
        assert!(surface.repaint(t, 0..=0).is_empty());
        assert_eq!(surface.pixels(), expected);
    };
    check(&mut surface, &t);
    send(&mut t, "a=f,i=2,r=1,s=1,v=1;/////w==");
    check(&mut surface, &t);
    send(&mut t, "a=d,d=i,i=2");
    check(&mut surface, &t);
    t.feed(b"\x1b[2;4H");
    send(&mut t, "a=p,i=3,p=1,C=1");
    check(&mut surface, &t);
    assert_eq!(t.placements().iter().map(|d| d.col).collect::<Vec<_>>(), [0, 3]);
}

#[test]
fn placement_offsets_keep_the_initial_clamp_after_restore() {
    let mut t = term(128);
    send(&mut t, "a=T,i=7,C=1,X=3,Y=4,c=2,r=1,s=1,v=1;AQIDBA==");
    let d = &t.placements()[0];
    assert_eq!((d.offset_x, d.offset_y, d.width, d.height), (1, 1, 3, 1));
    restore(&mut t);
    assert!(t.resize_with_pixels(8, 4, 8, 16));
    let d = &t.placements()[0];
    assert_eq!((d.offset_x, d.offset_y, d.width, d.height), (1, 1, 15, 15));
    assert!(t.resize_with_pixels(8, 4, 1, 1));
    let d = &t.placements()[0];
    assert_eq!((d.offset_x, d.offset_y, d.width, d.height), (1, 1, 2, 1));
}

#[test]
fn snapshot_carries_loop_counts_for_both_screens() {
    let mut t = term(128);
    for alt in [false, true] {
        if alt {
            t.feed(b"\x1b[?47h");
        }
        send(&mut t, "a=T,i=7,C=1,s=1,v=1;AQIDBA==");
        send(&mut t, "a=f,i=7,s=1,v=1,z=10;/////w==");
        send(&mut t, "a=a,i=7,r=1,z=10,s=3,v=3");
        assert!(t.tick_images(10));
        assert!(t.tick_images(10));
        if alt {
            assert!(t.tick_images(10));
            assert_eq!(t.tick_images_with_delay(10), (false, None));
        }
    }
    restore(&mut t);
    assert_eq!(t.tick_images_with_delay(10), (false, None));
    t.feed(b"\x1b[?47l");
    assert!(t.tick_images(10));
    assert_eq!(t.tick_images_with_delay(10), (false, None));
}

#[test]
fn automatic_ids_survive_deletion_erase_and_screen_switches() {
    let mut t = term(64);
    send(&mut t, "a=T,i=7,s=1,v=1,C=1;AQIDBA==");
    send(&mut t, "a=p,i=7,C=1");
    assert_eq!(t.snapshot_version(), 2);
    restore(&mut t);
    assert_eq!(t.placements()[1].placement, 1);
    send(&mut t, "a=p,i=7,p=1,C=1");
    assert_eq!(t.placements().len(), 3);
    send(&mut t, "a=d,d=i,i=7,p=1");
    assert_eq!(t.placements().len(), 2);
    send(&mut t, "a=d,d=i,i=7");
    assert_eq!(t.snapshot_version(), 5);
    assert_eq!(t.snapshot_for_reader(4, 65536), Err(crate::SnapshotError::UnsupportedVersion));
    restore(&mut t);
    send(&mut t, "a=p,i=7,C=1");
    assert_eq!(t.placements()[0].placement, 2);
    t.feed(b"\x1b[?1049h");
    send(&mut t, "a=T,i=8,s=1,v=1,C=1;AQIDBA==");
    assert_eq!(t.placements()[0].placement, 0);
    t.feed(b"\x1b[?1049l\x1b[2J");
    restore(&mut t);
    send(&mut t, "a=T,i=9,s=1,v=1,C=1;AQIDBA==");
    assert_eq!(t.placements()[0].placement, 3);
    t.feed(b"\x1b[?1049h");
    send(&mut t, "a=T,i=8,s=1,v=1,C=1;AQIDBA==");
    assert_eq!(t.placements()[0].placement, 1);
    t.feed(b"\x1bc");
    send(&mut t, "a=T,i=7,s=1,v=1,C=1;AQIDBA==");
    assert_eq!(t.placements()[0].placement, 0);
}

#[test]
fn relative_placement_keeps_its_automatic_parent() {
    let mut t = term(64);
    send(&mut t, "a=T,i=7,s=1,v=1,C=1;AQIDBA==");
    t.feed(b"\x1b[2;2H");
    send(&mut t, "a=T,i=8,s=1,v=1,C=1;AQIDBA==");
    t.feed(b"\x1b[3;3H");
    send(&mut t, "a=p,i=8,C=1");
    send(&mut t, "a=T,i=9,P=8,s=1,v=1,C=1;AQIDBA==");
    send(&mut t, "a=p,i=8,p=1,C=1");
    restore(&mut t);
    let placements = t.placements();
    let child = placements.iter().find(|d| d.image == 9).unwrap();
    assert_eq!((child.col, child.row), (1, 1));
    send(&mut t, "a=d,d=p,x=2,y=2");
    assert!(!t.placements().iter().any(|d| d.image == 9));
    assert_eq!(t.placements().iter().filter(|d| d.image == 8).count(), 2);
}

#[test]
fn wrapping_automatic_ids_replace_only_the_matching_internal_key() {
    let mut t = term(64);
    send(&mut t, "a=T,i=7,s=1,v=1,C=1;AQIDBA==");
    t.rasters.as_mut().unwrap().data.banks[0].next_placement = u32::MAX;
    restore(&mut t);
    send(&mut t, "a=p,i=7,C=1");
    assert_eq!(t.placements()[1].placement, u32::MAX);
    restore(&mut t);
    send(&mut t, "a=p,i=7,C=1");
    assert_eq!(t.placements().len(), 2);
    assert_eq!(t.placements()[1].placement, 0);
    restore(&mut t);
}

#[test]
fn snapshot_rejects_inconsistent_placement_keys() {
    let mut t = term(64);
    send(&mut t, "a=T,i=7,s=1,v=1,C=1;AQIDBA==");
    send(&mut t, "a=p,i=7,C=1");
    send(&mut t, "a=p,i=7,p=1,C=1");
    send(&mut t, "a=T,i=8,P=7,Q=1,s=1,v=1;AQIDBA==");
    // Force the explicit ID table without editing the wire commands.
    t.rasters.as_mut().unwrap().data.banks[0].next_placement = 99;
    let valid = t.snapshot().unwrap();
    for (index, id, parent) in [(1, 0, 0), (2, 3, 0), (0, 0, 4), (3, 2, 1)] {
        let mut t = Terminal::restore(&valid).unwrap();
        let p = &mut t.rasters.as_mut().unwrap().data.banks[0].placements[index];
        p.internal = id;
        p.parent_internal = parent;
        assert!(matches!(Terminal::restore(&t.snapshot().unwrap()), Err(crate::SnapshotError::Invalid)));
    }
    let p = &mut t.rasters.as_mut().unwrap().data.banks[0].placements[3];
    p.cmd.set(b'Q', 0);
    p.parent_internal = 42;
    assert!(matches!(Terminal::restore(&t.snapshot().unwrap()), Err(crate::SnapshotError::Invalid)));
}

#[test]
fn virtual_placeholders_prefer_named_placements() {
    let mut t = term(64);
    send(&mut t, "a=T,i=7,U=1,c=1,r=1,s=1,v=1;AQIDBA==");
    send(&mut t, "a=p,i=7,U=1,c=1,r=1,p=7");
    send(&mut t, "a=p,i=7,U=1,c=1,r=1,p=3");
    t.feed("\x1b[38;5;7m\u{10eeee}\u{305}\u{305}".as_bytes());
    restore(&mut t);
    assert_eq!(t.image_tiles()[0].placement, 3);
    send(&mut t, "a=d,d=i,i=7,p=3");
    assert_eq!(t.image_tiles()[0].placement, 7);
}

#[test]
fn decoding_tables_match_the_wire_domains() {
    for code in 0..=255u16 {
        let format = match code {
            0 | 32 => 32,
            24 | 100 => code as u32,
            _ => 0,
        };
        assert_eq!(wrap::kitty_format(code as u32), format);
        assert_eq!(wrap::raw_channels(code), matches!(code, 3 | 4));
        let dots = if (63..=126).contains(&code) { code - 63 } else { 64 };
        assert_eq!(wrap::sixel_dots(code), dots);
        for depth in 0..=255u16 {
            let components = match (code, depth) {
                (0, 1 | 2 | 4 | 8 | 16) | (3, 1 | 2 | 4 | 8) => 1,
                (2, 8 | 16) => 3,
                (4, 8 | 16) => 2,
                (6, 8 | 16) => 4,
                _ => 0,
            };
            assert_eq!(wrap::png_components(code, depth), components);
        }
    }
}

#[test]
fn image_range_checks_do_not_wrap_at_machine_limits() {
    for end in [0, 1, 12, MAX_BYTES as u64, u32::MAX as u64, u64::MAX] {
        for n in [0, 1, 12, end, end.saturating_sub(12), u32::MAX as u64, u64::MAX] {
            assert_eq!(wrap::png_chunk(n, end), n as u128 + 12 <= end as u128);
            for offset in [0, 1, end, u64::MAX] {
                assert_eq!(wrap::transfer_slice(offset, n, end),
                           offset as u128 + n as u128 <= end as u128);
            }
        }
    }
    let mut malformed = b"\x89PNG\r\n\x1a\n".to_vec();
    malformed.extend_from_slice(&u32::MAX.to_be_bytes());
    assert!(Bitmap::from_png(&malformed, MAX_BYTES).is_none());
    assert!(wrap::bitmap_budget(MAX_BYTES as u64, u64::MAX));
    assert!(!wrap::bitmap_budget(MAX_BYTES as u64 + 1, u64::MAX));
    assert!(!wrap::sixel_run(16384, MAX_BYTES as u64 + 1));
}

#[test]
fn placement_and_damage_cover_clipped_and_empty_spans() {
    for a in [0, 1, 2, 65535, 65536, u32::MAX] {
        assert_eq!(wrap::cell_metric(a), a.clamp(1, 65535));
        for b in [0, 1, 2, 65535, 65536, u32::MAX] {
            assert_eq!(wrap::crop_offset(a, b), a.min(b));
            for (left_end, right_end) in [(a, b), (u32::MAX, b), (b, a), (1, 2)] {
                assert_eq!(wrap::intersection_span(a, b, left_end, right_end),
                           (a.max(b), left_end.min(right_end).saturating_sub(a.max(b))));
                assert_eq!(wrap::union_span(a, b, left_end, right_end),
                           (a.min(b), left_end.max(right_end).saturating_sub(a.min(b))));
            }
        }
    }
}

#[test]
fn sixel_keeps_the_header_aspect_for_partial_raster_attributes() {
    for pair in ["0;0", "0;3", "4;0", "4;2"] {
        let data = format!("2q\"{pair};1;1@");
        let image = SixelDecoder::default().decode(data.as_bytes(), 24, true).unwrap();
        assert_eq!(image.height(), if pair == "4;2" { 2 } else { 5 });
    }
}

#[test]
fn retained_surface_distinguishes_reused_image_and_placement_ids() {
    let mut t = term(128);
    let mut surface = ImageSurface::new(16, 8).unwrap();
    for (payload, pixel) in [("/wAA/w==", [255, 0, 0, 255]), ("AP8A/w==", [0, 255, 0, 255])] {
        send(&mut t, &format!("a=T,i=7,p=1,C=1,s=1,v=1;{payload}"));
        assert!(!surface.repaint(&t, 0..=0).is_empty());
        assert_eq!(&surface.pixels()[..4], &pixel);
        assert!(surface.repaint(&t, 0..=0).is_empty());
        // Recreate the same placement before the next repaint.
        send(&mut t, "a=d,d=I,i=7");
    }
    assert!(!surface.repaint(&t, 0..=0).is_empty());
    assert!(surface.pixels().iter().all(|&b| b == 0));
}

#[test]
fn shared_anchor_tracks_history_and_eviction() {
    let mut t = Terminal::new(6, 3, 2).unwrap();
    t.resize_with_pixels(6, 3, 2, 2);
    t.set_image_limit(128);
    for id in 1..=2 {
        send(&mut t, &format!("a=T,i={id},p=1,C=1,c=1,r=2,s=1,v=1;AQIDBA=="));
    }
    for row in [0, -1, -2] {
        let draws = t.placements();
        assert_eq!(draws.len(), 2);
        for d in draws {
            assert_eq!((d.row, d.visible), (row, row > -2));
        }
        restore(&mut t);
        t.feed(if row == 0 { b"\r\n\r\n\r\n" } else { b"\r\n" });
    }
    assert!(t.placements().iter().all(|d| !d.visible));
}

#[test]
fn compact_edits_keep_static_layers_until_a_scroll_or_split_command() {
    let mut t = term(128);
    let mut surface = ImageSurface::new(16, 8).unwrap();
    send(&mut t, "a=T,i=1,p=1,C=1,s=1,v=1;/wAA/w==");
    t.feed(b"\x1b[4;1H");
    surface.repaint(&t, 0..=0);
    let revision = t.rasters.as_ref().unwrap().revision.clone();
    for bytes in [b"".as_slice(), b"\r", b"\x1b[?25h", b"\x1b[?25l", b"abc", b"\x1b[?25lX\x1b[?25h", b"1234"] {
        t.feed(bytes);
        assert!(std::sync::Arc::ptr_eq(&revision, &t.rasters.as_ref().unwrap().revision));
        assert!(surface.repaint(&t, 0..=0).is_empty());
    }
    assert!(t.cursor.pending);
    t.feed(b"x");
    assert!(!surface.repaint(&t, 0..=0).is_empty());
    assert!(surface.pixels().iter().all(|&v| v == 0));
    t.feed(b"\x1b[2");
    let revision = t.rasters.as_ref().unwrap().revision.clone();
    t.feed(b"J");
    assert!(!std::sync::Arc::ptr_eq(&revision, &t.rasters.as_ref().unwrap().revision));
}

#[test]
fn ascii_overwriting_a_virtual_tile_invalidates_the_image_surface() {
    let mut t = term(128);
    send(&mut t, "a=T,i=7,U=1,c=1,r=1,s=1,v=1;/wAA/w==");
    t.feed("\x1b[38;5;7m\u{10eeee}\r".as_bytes());
    let mut surface = ImageSurface::new(16, 8).unwrap();
    surface.repaint(&t, 0..=0);
    assert_eq!(surface.pixels()[3], 255);
    t.feed(b"\x1b[?25lX\x1b[?25h");
    assert!(!surface.repaint(&t, 0..=0).is_empty());
    assert!(surface.pixels().iter().all(|&v| v == 0));
}

#[test]
fn independent_surfaces_follow_text_scroll_and_cell_metrics() {
    let mut t = term(128);
    let mut a = ImageSurface::new(32, 16).unwrap();
    let mut b = ImageSurface::new(32, 16).unwrap();
    let check = |surface: &mut ImageSurface, t: &Terminal| {
        assert!(!surface.repaint(t, 0..=0).is_empty());
        let mut pixels = vec![0; 32 * 16 * 4];
        assert!(t.paint_images(32, 16, &mut pixels, 0..=0));
        assert_eq!(surface.pixels(), pixels);
        assert!(surface.repaint(t, 0..=0).is_empty());
    };
    t.feed(b"\x1b[2;3H");
    send(&mut t, "a=T,i=1,p=1,C=1,c=2,r=1,s=1,v=1;/wAA/w==");
    let before = t.snapshot().unwrap();
    check(&mut a, &t);
    check(&mut b, &t);
    assert_eq!(before, t.snapshot().unwrap());
    assert!(t.resize_with_pixels(8, 4, 4, 4));
    check(&mut a, &t);
    check(&mut b, &t);
    t.feed(b"\x1b[4;1H\n");
    check(&mut b, &t);
    check(&mut a, &t);
    t.set_image_limit(0);
    check(&mut a, &t);
    assert!(a.pixels().iter().all(|&v| v == 0));
    check(&mut b, &t);
}

#[test]
fn a_surface_can_switch_between_terminals_and_layer_ranges() {
    let mut a = term(128);
    let mut b = term(128);
    send(&mut a, "a=T,i=1,p=1,C=1,s=1,v=1;/wAA/w==");
    send(&mut b, "a=T,i=1,p=1,C=1,s=1,v=1;AP8A/w==");
    let mut surface = ImageSurface::new(16, 8).unwrap();
    for (t, z, color) in [
        (&a, 0, [255, 0, 0, 255]),
        (&b, 0, [0, 255, 0, 255]),
        (&b, 1, [0; 4]),
        (&a, 0, [255, 0, 0, 255]),
    ] {
        assert!(!surface.repaint(t, z..=z).is_empty());
        assert_eq!(&surface.pixels()[..4], &color);
        assert!(surface.repaint(t, z..=z).is_empty());
    }
}

#[test]
fn static_repaints_do_not_repeat_damage_when_the_engine_changes() {
    let blank = Terminal::new(8, 4, 0).unwrap();
    let mut image = term(128);
    send(&mut image, "a=T,i=1,p=1,C=1,s=1,v=1;/wAA/w==");
    let mut surface = ImageSurface::new(16, 8).unwrap();
    for t in [&blank, &image, &blank, &image] {
        assert!(!surface.repaint(t, 0..=0).is_empty());
        let pixels = surface.pixels().to_vec();
        assert_eq!(pixels[3] != 0, t.rasters.is_some());
        for _ in 0..3 {
            assert!(surface.repaint(t, 0..=0).is_empty());
            assert_eq!(surface.pixels(), pixels);
        }
    }
    assert!(!surface.repaint(&image, 1..=2).is_empty());
    assert!(surface.repaint(&image, 1..=2).is_empty());
    // A different range misses the revision cache but still projects
    // the same empty set of layers.
    assert!(surface.repaint(&image, 3..=4).is_empty());
    assert!(surface.pixels().iter().all(|&byte| byte == 0));
}

#[test]
fn exhausted_layer_ranges_do_not_reuse_visible_pixels() {
    let mut t = term(128);
    send(&mut t, "a=T,i=1,p=1,C=1,s=1,v=1;/wAA/w==");
    let mut surface = ImageSurface::new(16, 8).unwrap();
    let mut exhausted = 0..=0;
    assert_eq!(exhausted.next(), Some(0));
    for range in [0..=0, exhausted, i32::MIN..=0, 1..=i32::MAX, -1..=i32::MAX] {
        let visible = range.contains(&0);
        assert!(!surface.repaint(&t, range.clone()).is_empty());
        assert_eq!(surface.pixels()[3] == 255, visible);
        assert!(surface.repaint(&t, range).is_empty());
    }
}

#[test]
fn repaint_last_tracks_ranges_even_on_empty_terminals() {
    let blank = Terminal::new(8, 4, 0).unwrap();
    let mut image = term(128);
    send(&mut image, "a=T,i=1,p=1,C=1,s=1,v=1,z=-1;/wAA/w==");
    send(&mut image, "a=T,i=2,p=2,C=1,s=1,v=1,z=1;AP8A/w==");
    let mut surface = ImageSurface::new(16, 8).unwrap();
    assert_eq!(surface.repaint_last(&image).len(), 1);
    assert_eq!(&surface.pixels()[..4], &[0, 255, 0, 255]);
    assert!(surface.repaint_last(&image).is_empty());
    assert!(!surface.repaint_last(&blank).is_empty());
    assert!(surface.repaint(&blank, -1..=0).is_empty());
    assert!(surface.repaint_last(&blank).is_empty());
    assert!(!surface.repaint_last(&image).is_empty());
    assert_eq!(&surface.pixels()[..4], &[255, 0, 0, 255]);
    assert!(surface.repaint_last(&image).is_empty());
    send(&mut image, "a=d,d=I,i=1");
    assert!(!surface.repaint_last(&image).is_empty());
    assert!(surface.pixels().iter().all(|&byte| byte == 0));
    assert!(!surface.repaint(&image, 1..=1).is_empty());
    assert_eq!(&surface.pixels()[..4], &[0, 255, 0, 255]);
    assert!(surface.repaint_last(&image).is_empty());
}

#[test]
fn repaint_last_reuses_exhausted_and_partially_consumed_ranges() {
    let mut t = term(128);
    send(&mut t, "a=T,i=1,p=1,C=1,s=1,v=1;/wAA/w==");
    let mut surface = ImageSurface::new(16, 8).unwrap();
    let mut range = -1..=0;
    for visible in [true, true, false] {
        surface.repaint(&t, range.clone());
        assert!(surface.repaint_last(&t).is_empty());
        assert!(t.resize(8, 4));
        surface.repaint_last(&t);
        assert_eq!(surface.pixels()[3] == 255, visible);
        range.next();
    }
}
