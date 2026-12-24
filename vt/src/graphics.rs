//! Bounded raster decoders and a CPU compositor for headless hosts.
mod animation;
mod placeholder;
mod png;
mod sixel;
mod surface;
pub use sixel::SixelDecoder;
pub use surface::{ImageSurface, Rect};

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

fn scaled(pixels: u32, numerator: u32, denominator: u32) -> u32 {
    if denominator == 0 {
        return 0;
    }
    ((pixels as u64 * numerator as u64 + denominator as u64 / 2) / denominator as u64)
        .min(u32::MAX as u64) as u32
}

fn layout(t: &Terminal, img: &Bitmap, c: &Command) -> Draw {
    let (cw, ch) = metrics(t);
    let (x, y) = (c.get(b'x').min(img.width), c.get(b'y').min(img.height));
    let w = if x == img.width {
        0
    } else {
        wrap::source_span(c.get(b'w'), img.width - x)
    };
    let h = if y == img.height {
        0
    } else {
        wrap::source_span(c.get(b'h'), img.height - y)
    };
    let ox = c.get(b'X').min(cw - 1);
    let oy = c.get(b'Y').min(ch - 1);
    let (cols, rows) = (c.get(b'c'), c.get(b'r'));
    let mut width = cols.saturating_mul(cw).saturating_sub(ox);
    let mut height = rows.saturating_mul(ch).saturating_sub(oy);
    if cols == 0 && rows == 0 {
        width = w;
        height = h;
    } else if cols == 0 {
        width = scaled(height, w, h);
    } else if rows == 0 {
        height = scaled(width, h, w);
    }
    let fixed = cols > 0 && rows > 0;
    Draw {
        virtual_image: c.get(b'U') == 1,
        placement: c.get(b'p'),
        z: c.get(b'z') as i32,
        columns: if fixed {
            cols
        } else {
            width.saturating_add(ox).div_ceil(cw)
        },
        rows: if fixed {
            rows
        } else {
            height.saturating_add(oy).div_ceil(ch)
        },
        offset_x: ox,
        offset_y: oy,
        width,
        height,
        source_x: x,
        source_y: y,
        source_width: w,
        source_height: h,
        ..Draw::default()
    }
}

impl Bank {
    fn draws(&self, t: &Terminal) -> Vec<Draw> {
        let mut draws = Vec::with_capacity(self.placements.len());
        // Multiple placements can share one anchor. Keep the first pin
        // inline and allocate an index only for additional positions.
        let mut first_pin = 0;
        let mut first_pos = None;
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
                        let pin = cell.annotation.pin;
                        if pin != 0 {
                            let pos = (x as i32, i as i32 - t.history.len() as i32);
                            if first_pin == 0 || first_pin == pin {
                                first_pin = pin;
                                first_pos = Some(pos);
                            } else {
                                pins.insert(pin, pos);
                            }
                        }
                    }
                }
            }
        }
        let position = |pin| {
            if pin == first_pin { first_pos } else { pins.get(&pin).copied() }
        };
        for p in &self.placements {
            let c = &p.cmd;
            let mut d = self
                .image(p.image)
                .map(|i| layout(t, i.bitmap(), c))
                .unwrap_or_default();
            d.image = p.image;
            draws.push(d);
        }
        // Resolve from roots on each read. Replacing a named parent can put it
        // after its children in insertion order and outside the viewport.
        let mut origins = std::collections::BTreeMap::new();
        let relative = self.placements.iter().any(|p| p.cmd.get(b'P') != 0);
        if relative && draws.iter().any(|d| d.virtual_image) {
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
        // Only relative placements need a parent index. Keep the lookup by
        // pin for every placement so scrolling still moves ordinary images.
        let mut parents = std::collections::BTreeMap::new();
        if relative {
            for (p, d) in self.placements.iter().zip(&draws) {
                if let Some(pos) = position(p.pin) {
                    origins.entry((p.image, d.placement)).or_insert(pos);
                }
                parents.insert((p.image, p.cmd.get(b'p')), &p.cmd);
            }
        }
        for (p, d) in self.placements.iter().zip(&mut draws) {
            let mut location = position(p.pin);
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
}

fn blend(dst: &mut [u8], src: &[u8]) {
    let a = src[3] as u32;
    if a == 0 {
        return;
    }
    if a == 255 || dst[3] == 0 {
        dst.copy_from_slice(src);
        return;
    }
    let b = dst[3] as u32 * (255 - a);
    let opacity = a * 255 + b;

    for i in 0..3 {
        dst[i] = ((src[i] as u32 * a * 255 + dst[i] as u32 * b + opacity / 2) / opacity) as u8;
    }
    dst[3] = ((opacity + 127) / 255) as u8;
}

/// Logical image storage on the active screen. Temporary decoder allocations,
/// placement metadata, and host surfaces are outside the decoded byte budget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageUsage {
    pub limit: usize,
    pub decoded_bytes: usize,
    pub pending_bytes: usize,
    pub images: usize,
    pub frames: usize,
    pub placements: usize,
}

impl Terminal {
    pub fn image_usage(&self) -> Option<ImageUsage> {
        let b = self.bank()?;
        Some(ImageUsage {
            limit: self.rasters.as_ref()?.limit,
            decoded_bytes: b.images.iter().map(|img| img.cost()).sum(),
            pending_bytes: b.pending.as_ref().map_or(0, |(_, data)| data.len()),
            images: b.images.len(),
            frames: b.images.iter().map(|img| img.frames.len()).sum(),
            placements: b.placements.len(),
        })
    }
}
