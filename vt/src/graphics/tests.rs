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
