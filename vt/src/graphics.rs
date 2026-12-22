//! Bounded raster decoders and a CPU compositor for headless hosts.
mod animation;
mod placeholder;
mod png;
mod sixel;
pub use sixel::SixelDecoder;

/// External Kitty media. Hosts retain ownership of these resources.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Medium {
    File,
    TemporaryFile,
    SharedMemory,
}

/// Host-approved bytes for an exact medium and name during a single feed call.
pub struct Source<'a> {
    pub medium: Medium,
    pub name: &'a [u8],
    pub bytes: &'a [u8],
}

pub const MAX_BYTES: usize = 64 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bitmap {
    width: u32,
    height: u32,
    rgba: std::sync::Arc<Vec<u8>>,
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
            rgba: rgba.into(),
        })
    }
}

#[cfg(test)]
mod tests;

pub(crate) mod kitty;
use crate::Terminal;
use kitty::{Bank, Command};

/// A resolved viewport rectangle. Negative positions indicate clipped edges.
#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct Draw {
    pub image: u32,
    pub placement: u32,
    pub z: i32,
    pub col: i32,
    pub row: i32,
    pub columns: u32,
    pub rows: u32,
    pub visible: bool,
    pub virtual_image: bool,
    /// Optional single-cell clip in viewport coordinates.
    pub clip: Option<(u32, u32)>,
    pub offset_x: u32,
    pub offset_y: u32,
    pub width: u32,
    pub height: u32,
    pub source_x: u32,
    pub source_y: u32,
    pub source_width: u32,
    pub source_height: u32,
}

impl Draw {
    fn contains(&self, x: i32, y: i32) -> bool {
        self.visible
            && x >= self.col
            && y >= self.row
            && x < self.col.saturating_add_unsigned(self.columns)
            && y < self.row.saturating_add_unsigned(self.rows)
    }
}

fn metrics(t: &Terminal) -> (u32, u32) {
    let (w, h, _) = t.metrics.unwrap_or((1, 1, 0));
    (w.clamp(1, 65535), h.clamp(1, 65535))
}

fn layout(t: &Terminal, img: &Bitmap, c: &Command) -> Option<Draw> {
    let (cw, ch) = metrics(t);
    let (x, y) = (c.get(b'x'), c.get(b'y'));
    if x >= img.width || y >= img.height {
        return None;
    }
    assert!(x < img.width && y < img.height);
    let w = wrap::source_span(c.get(b'w'), img.width - x);
    let h = wrap::source_span(c.get(b'h'), img.height - y);
    let ox = c.get(b'X').min(cw - 1);
    let oy = c.get(b'Y').min(ch - 1);
    let mut width = c.get(b'c').checked_mul(cw)?.saturating_sub(ox);
    let mut height = c.get(b'r').checked_mul(ch)?.saturating_sub(oy);
    if width == 0 && height == 0 {
        width = w;
        height = h;
    } else if width == 0 {
        width = height.checked_mul(w)?.div_ceil(h);
    } else if height == 0 {
        height = width.checked_mul(h)?.div_ceil(w);
    }
    if width > i32::MAX as u32 || height > i32::MAX as u32 {
        return None;
    }
    Some(Draw {
        virtual_image: c.get(b'U') == 1,
        placement: c.get(b'p'),
        z: c.get(b'z') as i32,
        columns: (width + ox).div_ceil(cw),
        rows: (height + oy).div_ceil(ch),
        offset_x: ox,
        offset_y: oy,
        width,
        height,
        source_x: x,
        source_y: y,
        source_width: w,
        source_height: h,
        ..Draw::default()
    })
}

impl Bank {
    fn draws(&self, t: &Terminal) -> Vec<Draw> {
        let mut draws: Vec<Draw> = Vec::new();
        let mut pins = std::collections::BTreeMap::new();
        if !self.placements.is_empty() {
            for (i, r) in t
                .history
                .iter()
                .chain((0..t.rows as usize).map(|y| &t.grid[y]))
                .enumerate()
            {
                if let Some(cells) = r.cells.expanded.get() {
                    for (x, cell) in cells.iter().enumerate() {
                        if cell.annotation.pin != 0 {
                            pins.insert(
                                cell.annotation.pin,
                                (x as i32, i as i32 - t.history.len() as i32),
                            );
                        }
                    }
                }
            }
        }
        for p in &self.placements {
            let c = &p.cmd;
            let mut d = self
                .image(p.image)
                .and_then(|i| layout(t, i.bitmap(), c))
                .unwrap_or_default();
            d.image = p.image;
            draws.push(d);
        }
        // Resolve from roots on each read. Replacing a named parent can put it
        // after its children in insertion order and outside the viewport.
        let mut origins = std::collections::BTreeMap::new();
        if self.placements.iter().any(|p| p.cmd.get(b'P') != 0)
            && draws.iter().any(|d| d.virtual_image)
        {
            for tile in t.virtual_tiles(&draws) {
                if let Some((x, y)) = tile.clip {
                    let origin = origins
                        .entry((tile.image, tile.placement))
                        .or_insert((x as i32, y as i32));
                    origin.0 = origin.0.min(x as i32);
                    origin.1 = origin.1.min(y as i32);
                }
            }
        }
        for (p, d) in self.placements.iter().zip(&draws) {
            if let Some(&pos) = pins.get(&p.pin) {
                origins.entry((p.image, d.placement)).or_insert(pos);
            }
        }
        let parents: std::collections::BTreeMap<_, _> = self
            .placements
            .iter()
            .map(|p| ((p.image, p.cmd.get(b'p')), &p.cmd))
            .collect();
        for (p, d) in self.placements.iter().zip(&mut draws) {
            let mut location = pins.get(&p.pin).copied();
            let mut cmd = &p.cmd;
            let (mut dx, mut dy) = (0i64, 0i64);
            for _ in 0..8 {
                let key = (cmd.get(b'P'), cmd.get(b'Q'));
                if key.0 == 0 {
                    break;
                }
                dx += cmd.get(b'H') as i32 as i64;
                dy += cmd.get(b'V') as i32 as i64;
                if let Some(&(x, y)) = origins.get(&key) {
                    location = Some((
                        (x as i64 + dx).clamp(i32::MIN as i64, i32::MAX as i64) as i32,
                        (y as i64 + dy).clamp(i32::MIN as i64, i32::MAX as i64) as i32,
                    ));
                    break;
                }
                let Some(parent) = parents.get(&key) else {
                    break;
                };
                cmd = parent;
            }
            if let Some((x, y)) = location {
                d.col = x;
                d.row = y;
                d.visible = d.width > 0
                    && d.height > 0
                    && x < t.cols as i32
                    && y < t.rows as i32
                    && x.saturating_add_unsigned(d.columns) > 0
                    && y.saturating_add_unsigned(d.rows) > 0;
            }
        }
        draws
    }
}

impl Terminal {
    /// Resolve current placements in paint order, including offscreen entries.
    pub fn placements(&self) -> Vec<Draw> {
        let mut draws = self.bank().map_or_else(Vec::new, |b| b.draws(self));
        draws.sort_by_key(|d| d.z);
        draws
    }

    /// Blend one inclusive range of z layers into an existing RGBA8 surface.
    pub fn paint_images(
        &self,
        width: u32,
        height: u32,
        output: &mut [u8],
        layers: std::ops::RangeInclusive<i32>,
    ) -> bool {
        if size(width, height, MAX_BYTES) != Some(output.len()) {
            return false;
        }
        let (cw, ch) = metrics(self);
        for d in self.image_tiles() {
            if !d.visible || !layers.contains(&d.z) {
                continue;
            }
            let bitmap = self.image(d.image).unwrap();
            let left = d.col as i64 * cw as i64 + d.offset_x as i64;
            let top = d.row as i64 * ch as i64 + d.offset_y as i64;
            let (x1, y1, x2, y2) = if let Some((x, y)) = d.clip {
                let x = x as i64 * cw as i64;
                let y = y as i64 * ch as i64;
                (
                    x,
                    y,
                    (x + cw as i64).min(width as i64),
                    (y + ch as i64).min(height as i64),
                )
            } else {
                (0, 0, width as i64, height as i64)
            };
            for y in top.max(y1)..(top + d.height as i64).min(y2) {
                let sy = d.source_y as i64 + (y - top) * d.source_height as i64 / d.height as i64;
                for x in left.max(x1)..(left + d.width as i64).min(x2) {
                    let sx =
                        d.source_x as i64 + (x - left) * d.source_width as i64 / d.width as i64;
                    let from = (sy * bitmap.width as i64 + sx) as usize * 4;
                    let to = (y * width as i64 + x) as usize * 4;
                    blend(&mut output[to..to + 4], &bitmap.rgba[from..from + 4]);
                }
            }
        }
        true
    }
}

fn blend(dst: &mut [u8], src: &[u8]) {
    let a = src[3] as u32;
    let b = dst[3] as u32 * (255 - a);
    let opacity = a * 255 + b;
    if opacity == 0 {
        return;
    }
    for i in 0..3 {
        dst[i] = ((src[i] as u32 * a * 255 + dst[i] as u32 * b + opacity / 2) / opacity) as u8;
    }
    dst[3] = ((opacity + 127) / 255) as u8;
}
