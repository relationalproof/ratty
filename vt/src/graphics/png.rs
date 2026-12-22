//! PNG to straight-alpha RGBA8. Each Adam7 pass has its own filter history.
use super::{Bitmap, MAX_BYTES, inflate, size};

fn word(b: &[u8]) -> u32 {
    u32::from_be_bytes(b[..4].try_into().unwrap())
}

pub(crate) fn crc(body: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in body {
        c ^= b as u32;
        for _ in 0..8 {
            c = (c >> 1) ^ if c & 1 != 0 { 0xedb88320 } else { 0 };
        }
    }
    !c
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = a as i32 + b as i32 - c as i32;
    let da = (p - a as i32).abs();
    let db = (p - b as i32).abs();
    let dc = (p - c as i32).abs();
    if da <= db && da <= dc {
        a
    } else if db <= dc {
        b
    } else {
        c
    }
}

fn unfilter(filter: u8, row: &mut [u8], prev: &[u8], stride: usize) -> Option<()> {
    for i in 0..row.len() {
        let (a, c) = if i >= stride {
            (row[i - stride], prev[i - stride])
        } else {
            (0, 0)
        };
        let b = prev[i];
        row[i] = row[i].wrapping_add(match filter {
            0 => 0,
            1 => a,
            2 => b,
            3 => ((a as u16 + b as u16) / 2) as u8,
            4 => paeth(a, b, c),
            _ => return None,
        });
    }
    Some(())
}

struct Format<'a> {
    depth: usize,
    kind: u8,
    palette: &'a [u8],
    alpha: &'a [u8],
}

impl Format<'_> {
    fn pixel(&self, row: &[u8], start: usize) -> Option<[u8; 4]> {
        let d = self.depth;
        let sample = |i: usize| -> u16 {
            let bit = start + i * d;
            if d == 16 {
                u16::from_be_bytes([row[bit / 8], row[bit / 8 + 1]])
            } else {
                ((row[bit / 8] >> (8 - d - bit % 8)) as u16) & ((1 << d) - 1)
            }
        };
        let value = |i| {
            if d == 16 {
                (sample(i) >> 8) as u8
            } else {
                (sample(i) * 255 / ((1 << d) - 1)) as u8
            }
        };
        let opaque = |count: usize| {
            if self.alpha.len() == count * 2
                && (0..count).all(|i| sample(i).to_be_bytes() == self.alpha[i * 2..i * 2 + 2])
            {
                0
            } else {
                255
            }
        };
        Some(match self.kind {
            0 => [value(0), value(0), value(0), opaque(1)],
            2 => [value(0), value(1), value(2), opaque(3)],
            3 => {
                let i = sample(0) as usize;
                let rgb = self.palette.get(3 * i..3 * i + 3)?;
                [
                    rgb[0],
                    rgb[1],
                    rgb[2],
                    self.alpha.get(i).copied().unwrap_or(255),
                ]
            }
            4 => [value(0), value(0), value(0), value(1)],
            _ => [value(0), value(1), value(2), value(3)],
        })
    }
}

fn chunk<'a>(data: &mut &'a [u8]) -> Option<(&'a [u8], &'a [u8])> {
    let len = word(data.get(..4)?) as usize;
    let block = data.get(4..8 + len)?;
    if crc(block) != word(data.get(8 + len..12 + len)?) {
        return None;
    }
    *data = &data[12 + len..];
    Some(block.split_at(4))
}

pub(super) fn decode(data: &[u8], limit: usize) -> Option<Bitmap> {
    if data.len() > MAX_BYTES {
        return None;
    }
    let mut rest = data.strip_prefix(b"\x89PNG\r\n\x1a\n")?;
    let (name, h) = chunk(&mut rest)?;
    if name != b"IHDR" || h.len() != 13 || h[10..12] != [0, 0] || h[12] > 1 {
        return None;
    }
    let (width, height) = (word(h), word(&h[4..]));
    let len = size(width, height, limit)?;
    let mut f = Format {
        depth: h[8] as usize,
        kind: h[9],
        palette: &[],
        alpha: &[],
    };
    let components = match (f.kind, f.depth) {
        (0, 1 | 2 | 4 | 8 | 16) | (3, 1 | 2 | 4 | 8) => 1,
        (2, 8 | 16) => 3,
        (4, 8 | 16) => 2,
        (6, 8 | 16) => 4,
        _ => return None,
    };
    let mut stream = Vec::new();
    let mut started = false;
    let mut ended = false;
    loop {
        let (kind, bytes) = chunk(&mut rest)?;
        match kind {
            b"PLTE"
                if !started
                    && f.palette.is_empty()
                    && !bytes.is_empty()
                    && bytes.len() <= 768
                    && bytes.len() % 3 == 0
                    && !matches!(f.kind, 0 | 4) =>
            {
                f.palette = bytes
            }
            b"tRNS"
                if !started
                    && f.alpha.is_empty()
                    && match f.kind {
                        0 => bytes.len() == 2,
                        2 => bytes.len() == 6,
                        3 => !bytes.is_empty() && bytes.len() <= f.palette.len() / 3,
                        _ => false,
                    } =>
            {
                f.alpha = bytes
            }
            b"IDAT" if !ended => {
                started = true;
                stream.extend_from_slice(bytes);
            }
            b"IEND" if bytes.is_empty() && rest.is_empty() => break,
            _ if kind[0].is_ascii_lowercase() && kind != b"tRNS" => ended = started,
            _ => return None,
        }
    }
    let bits = f.depth * components;
    let mut passes = Vec::new();
    let mut total = 0usize;
    let pattern: &[(usize, usize, usize, usize)] = if h[12] == 0 {
        &[(0, 0, 1, 1)]
    } else {
        &[
            (0, 0, 8, 8),
            (4, 0, 8, 8),
            (0, 4, 4, 8),
            (2, 0, 4, 4),
            (0, 2, 2, 4),
            (1, 0, 2, 2),
            (0, 1, 1, 2),
        ]
    };
    for &(x, y, dx, dy) in pattern {
        let cols = (width as usize).saturating_sub(x).div_ceil(dx);
        let rows = (height as usize).saturating_sub(y).div_ceil(dy);
        if cols == 0 || rows == 0 {
            continue;
        }
        let pitch = (cols * bits).div_ceil(8);
        total += rows * (1 + pitch);
        passes.push((x, y, dx, dy, cols, rows, pitch));
    }
    let mut decoded = inflate(&stream, total)?;
    let mut rgba = vec![0; len];
    let mut pos = 0;
    for (x, y, dx, dy, cols, rows, pitch) in passes {
        let mut prev = vec![0; pitch];
        for r in 0..rows {
            let filter = decoded[pos];
            let row = &mut decoded[pos + 1..pos + 1 + pitch];
            unfilter(filter, row, &prev, bits.div_ceil(8))?;
            for col in 0..cols {
                let dest = 4 * ((y + r * dy) * width as usize + x + col * dx);
                rgba[dest..dest + 4].copy_from_slice(&f.pixel(row, col * bits)?);
            }
            prev.copy_from_slice(row);
            pos += pitch + 1;
        }
    }
    Some(Bitmap {
        width,
        height,
        rgba: rgba.into(),
    })
}
