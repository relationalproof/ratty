//! Bounded raster decoders and a CPU compositor for headless hosts.
mod png;
mod sixel;

pub const MAX_BYTES: usize = 64 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bitmap {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

fn size(w: u32, h: u32, limit: usize) -> Option<usize> {
    if w == 0 || h == 0 || w > 16384 || h > 16384 {
        return None;
    }
    let bytes = w as usize * h as usize * 4;
    (bytes <= limit.min(MAX_BYTES)).then_some(bytes)
}

fn inflate(data: &[u8], len: usize) -> Option<Vec<u8>> {
    let mut bytes = vec![0; len];
    (zip::decompress(data, &mut bytes).ok()? == len).then_some(bytes)
}

impl Bitmap {
    pub fn width(&self) -> u32 {
        self.width
    }
    pub fn height(&self) -> u32 {
        self.height
    }
    /// Straight-alpha RGBA8 pixels in row-major order.
    pub fn pixels(&self) -> &[u8] {
        &self.rgba
    }

    pub fn from_png(data: &[u8], limit: usize) -> Option<Self> {
        png::decode(data, limit)
    }
    pub fn from_raw(
        width: u32,
        height: u32,
        channels: u8,
        data: &[u8],
        limit: usize,
    ) -> Option<Self> {
        let len = size(width, height, limit)?;
        if !matches!(channels, 3 | 4) || data.len() != len / 4 * channels as usize {
            return None;
        }
        let mut rgba = Vec::with_capacity(len);
        if channels == 3 {
            for p in data.chunks_exact(3) {
                rgba.extend_from_slice(p);
                rgba.push(255);
            }
        } else {
            rgba.extend_from_slice(data);
        }
        Some(Self {
            width,
            height,
            rgba,
        })
    }
}

#[cfg(test)]
mod tests;
