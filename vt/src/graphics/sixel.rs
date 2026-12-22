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

/// Color registers retained across successful Sixel transfers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SixelDecoder(pub(crate) [[u8; 4]; 256]);

impl Default for SixelDecoder {
    fn default() -> Self {
        // DEC colors followed by the cube and gray ramp used by libsixel.
        let initial = [
            [0, 0, 0],
            [51, 51, 204],
            [204, 33, 33],
            [51, 204, 51],
            [204, 51, 204],
            [51, 204, 204],
            [204, 204, 51],
            [135, 135, 135],
            [66, 66, 66],
            [84, 84, 153],
            [153, 66, 66],
            [84, 153, 84],
            [153, 84, 153],
            [84, 153, 153],
            [153, 153, 84],
            [204, 204, 204],
        ];
        let mut colors = [[0, 0, 0, 255]; 256];
        for (i, pixel) in colors.iter_mut().enumerate() {
            let rgb = if i < 16 {
                initial[i]
            } else if i < 232 {
                let k = (i - 16) as u8;
                [k / 36 * 42, k / 6 % 6 * 42, k % 6 * 42]
            } else {
                [(i - 232) as u8 * 11; 3]
            };
            pixel[..3].copy_from_slice(&rgb);
        }
        Self(colors)
    }
}

fn scan(
    mut data: &[u8],
    output: Option<&mut Bitmap>,
    palette: &mut [[u8; 4]; 256],
    ratio: &mut (u32, u32),
) -> Option<(u32, u32)> {
    let (mut x, mut y, mut width, mut height, mut steps) = (0u32, 0u32, 0u32, 0u32, 0usize);
    let mut dest = output.map(|b| (b.width, std::sync::Arc::make_mut(&mut b.rgba)));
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
                let [pan, pad, w, h, _] = params(&mut data)?;
                if pan > 0 && pad > 0 {
                    *ratio = (pan, pad);
                }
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
        if let Some((stride, pixels)) = &mut dest {
            for bit in 0..6 {
                if dots & (1 << bit) == 0 {
                    continue;
                }
                let start = (y + bit) * *stride;
                for column in x..end {
                    let i = (start + column) as usize * 4;
                    pixels[i..i + 4].copy_from_slice(&palette[ink]);
                }
            }
        }
        x = end;
    }
    Some((width, height))
}

impl Bitmap {
    /// Decode a numeric DCS header followed by q and the Sixel data, excluding ST.
    pub fn from_sixel(data: &[u8], limit: usize) -> Option<Self> {
        SixelDecoder::default().decode(data, limit, false)
    }
}

impl SixelDecoder {
    /// Decode using persistent registers. Optionally honor vertical pixel aspect.
    pub fn decode(&mut self, mut data: &[u8], limit: usize, aspect: bool) -> Option<Bitmap> {
        let header = params(&mut data)?;
        let mut ratio = (
            match header[0] {
                2 => 5,
                3 | 4 => 3,
                7..=9 => 1,
                _ => 2,
            },
            1,
        );
        let body = data.strip_prefix(b"q")?;
        let mut colors = self.0;
        let (width, height) = scan(body, None, &mut colors, &mut ratio)?;
        let out_h = if aspect {
            (height as u64 * ratio.0 as u64).div_ceil(ratio.1 as u64) as u32
        } else {
            height
        };
        let bytes = size(width, out_h, limit)?;
        let mut rgba = vec![0; size(width, height, limit)?];
        if header[1] != 1 {
            for pixel in rgba.chunks_exact_mut(4) {
                pixel.copy_from_slice(&colors[0]);
            }
        }
        let mut bitmap = Bitmap {
            width,
            height,
            rgba: rgba.into(),
        };
        colors = self.0;
        scan(body, Some(&mut bitmap), &mut colors, &mut ratio)?;
        self.0 = colors;
        if out_h != height {
            let stride = width as usize * 4;
            let mut scaled = Vec::with_capacity(bytes);
            for y in 0..out_h {
                let start = (y * ratio.1 / ratio.0) as usize * stride;
                scaled.extend_from_slice(&bitmap.rgba[start..start + stride]);
            }
            bitmap.height = out_h;
            bitmap.rgba = scaled.into();
        }
        Some(bitmap)
    }
}
