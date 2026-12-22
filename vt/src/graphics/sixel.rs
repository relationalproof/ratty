//! Decode a Sixel DCS body in two passes so sparse rows cannot force repeated resizing.
use super::{Bitmap, MAX_BYTES, size};

fn params(data: &mut &[u8]) -> Option<[u32; 5]> {
    let mut values = [0; 5];
    let mut i = 0;
    while let Some((&b, rest)) = data.split_first() {
        match b {
            b'0'..=b'9' => {
                let v = values.get_mut(i)?;
                *v = *v * 10 + (b - b'0') as u32;
                if *v > 65535 {
                    return None;
                }
            }
            b';' => i += 1,
            _ => break,
        }
        *data = rest;
    }
    Some(values)
}

fn color(mode: u32, a: u32, b: u32, c: u32) -> Option<[u8; 4]> {
    if b > 100 || c > 100 {
        return None;
    }
    let pct = |v| ((v * 255u32 + 50) / 100) as u8;
    match mode {
        2 if a <= 100 => Some([pct(a), pct(b), pct(c), 255]),
        1 if a <= 360 => {
            // DEC HLS places blue at zero degrees.
            let h = (a + 240) % 360;
            let chroma = (100 - (2 * b).abs_diff(100)) * c;
            let x = chroma * (60 - (h % 120).abs_diff(60)) / 60;
            let m = b * 100 - chroma / 2;
            let component = |v| (((v + m) * 255u32 + 5000) / 10000) as u8;
            let (r, g, b) = match h / 60 {
                0 => (chroma, x, 0),
                1 => (x, chroma, 0),
                2 => (0, chroma, x),
                3 => (0, x, chroma),
                4 => (x, 0, chroma),
                _ => (chroma, 0, x),
            };
            Some([component(r), component(g), component(b), 255])
        }
        _ => None,
    }
}

fn scan(mut data: &[u8], mut output: Option<&mut Bitmap>) -> Option<(u32, u32)> {
    let (mut x, mut y, mut width, mut height, mut steps) = (0u32, 0u32, 0u32, 0u32, 0usize);
    let mut palette = [[0, 0, 0, 255]; 256];
    for (i, p) in palette.iter_mut().enumerate().take(16) {
        let v = if i < 8 { 192 } else { 255 };
        for j in 0..3 {
            if i & (1 << j) != 0 {
                p[j] = v;
            }
        }
    }
    let mut ink = 15;
    while let Some((&op, rest)) = data.split_first() {
        data = rest;
        let mut n = 1;
        let mut ch = op;
        match op {
            b'$' => {
                x = 0;
                continue;
            }
            b'-' => {
                x = 0;
                y += 6;
                if y > 16384 {
                    return None;
                }
                continue;
            }
            b'"' => {
                let [_, _, w, h, _] = params(&mut data)?;
                width = width.max(w);
                height = height.max(h);
                continue;
            }
            b'#' => {
                let [index, mode, a, b, c] = params(&mut data)?;
                ink = index as usize;
                let slot = palette.get_mut(ink)?;
                if mode != 0 {
                    *slot = color(mode, a, b, c)?;
                }
                continue;
            }
            b'!' => {
                n = params(&mut data)?[0].max(1);
                (ch, data) = data.split_first().map(|(&c, r)| (c, r))?;
            }
            0..=32 => continue,
            _ => {}
        }
        if !(63..=126).contains(&ch) {
            return None;
        }
        let dots = ch - 63;
        let end = x + n;
        steps += n as usize;
        if end > 16384 || steps > MAX_BYTES {
            return None;
        }
        width = width.max(end);
        height = height.max(y + u32::from(8 - dots.leading_zeros() as u8).max(1));
        if let Some(bitmap) = output.as_deref_mut() {
            for bit in 0..6 {
                if dots & (1 << bit) == 0 {
                    continue;
                }
                let start = (y + bit) * bitmap.width;
                for column in x..end {
                    let i = (start + column) as usize * 4;
                    bitmap.rgba[i..i + 4].copy_from_slice(&palette[ink]);
                }
            }
        }
        x = end;
    }
    Some((width, height))
}

impl Bitmap {
    /// Decode a numeric DCS header followed by q and the Sixel data, excluding ST.
    pub fn from_sixel(mut data: &[u8], limit: usize) -> Option<Self> {
        let transparent = params(&mut data)?[1] == 1;
        let body = data.strip_prefix(b"q")?;
        let (width, height) = scan(body, None)?;
        let mut rgba = vec![0; size(width, height, limit)?];
        if !transparent {
            for p in rgba.chunks_exact_mut(4) {
                p[3] = 255;
            }
        }
        let mut bitmap = Bitmap {
            width,
            height,
            rgba,
        };
        scan(body, Some(&mut bitmap))?;
        Some(bitmap)
    }
}
