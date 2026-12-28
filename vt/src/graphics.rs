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
    if !wrap::bitmap_shape(w, h) {
        return None;
    }
    let bytes = w as usize * h as usize * 4;
    wrap::bitmap_budget(bytes as u64, limit as u64).then_some(bytes)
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
        if !wrap::raw_channels(channels as u16) || data.len() != len / 4 * channels as usize {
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
    /// The supplied Kitty placement ID or the screen's automatic ID.
    /// Only explicitly named placements are addressable by their ID.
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
    fn locate(&mut self, t: &Terminal, location: Option<(i32, i32)>) {
        if let Some((x, y)) = location {
            self.col = x;
            self.row = y;
            // An explicit cell rectangle can be on screen before it
            // has a pixel extent. The compositor skips empty bounds.
            self.visible = self.columns > 0
                && self.rows > 0
                && x < t.cols as i32
                && y < t.rows as i32
                && x.saturating_add_unsigned(self.columns) > 0
                && y.saturating_add_unsigned(self.rows) > 0;
        }
    }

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
    (wrap::cell_metric(w), wrap::cell_metric(h))
}

fn scaled(pixels: u32, numerator: u32, denominator: u32) -> u32 {
    if denominator == 0 {
        return 0;
    }
    ((pixels as u64 * numerator as u64 + denominator as u64 / 2) / denominator as u64)
        .min(u32::MAX as u64) as u32
}

fn layout(t: &Terminal, img: &Bitmap, c: &Command) -> Draw {
    // An empty placement command comes from Sixel, which keeps its
    // one-pixel fallback. Kitty needs both axes to infer a cell span.
    let measured = c.0.is_empty() || matches!(t.metrics, Some((1.., 1.., _)));
    let (cw, ch) = metrics(t);
    // Decode the placement once per draw. Walking backward preserves
    // Command::get's first-match behavior for a restored command.
    let mut d = Draw::default();
    for &(key, value) in c.0.iter().rev() {
        let n = value as u32;
        match key {
            b'x' => d.source_x = wrap::crop_offset(n, img.width),
            b'y' => d.source_y = wrap::crop_offset(n, img.height),
            b'w' => d.source_width = n,
            b'h' => d.source_height = n,
            b'X' => d.offset_x = n,
            b'Y' => d.offset_y = n,
            b'c' => d.columns = n,
            b'r' => d.rows = n,
            b'U' => d.virtual_image = n == 1,
            b'p' => d.placement = n,
            b'z' => d.z = n as i32,
            _ => {}
        }
    }
    d.source_width = if d.source_x == img.width {
        0
    } else {
        wrap::source_span(d.source_width, img.width - d.source_x)
    };
    d.source_height = if d.source_y == img.height {
        0
    } else {
        wrap::source_span(d.source_height, img.height - d.source_y)
    };
    if !measured {
        if d.columns == 0 && d.rows == 0 {
            d.width = d.source_width;
            d.height = d.source_height;
        } else {
            (d.columns, d.rows) = wrap::unmeasured_placement(d.columns, d.rows);
        }
        return d;
    }
    // Stored offsets survive changes to the cell size. Only the offsets
    // used to compute the new extents need to fit the current cell.
    let x = wrap::placement_offset(d.offset_x, cw);
    let y = wrap::placement_offset(d.offset_y, ch);
    d.width = d.columns.saturating_mul(cw).saturating_sub(x);
    d.height = d.rows.saturating_mul(ch).saturating_sub(y);
    if d.columns == 0 || d.rows == 0 {
        if d.columns == 0 && d.rows == 0 {
            d.width = d.source_width;
            d.height = d.source_height;
        } else if d.columns == 0 {
            d.width = scaled(d.height, d.source_width, d.source_height);
        } else {
            d.height = scaled(d.width, d.source_height, d.source_width);
        }
        d.columns = wrap::placement_end(d.width, x).div_ceil(cw);
        d.rows = wrap::placement_end(d.height, y).div_ceil(ch);
    }
    d
}

impl Bank {
    fn draw(&self, t: &Terminal, p: &kitty::Placement) -> Draw {
        let c = &p.cmd;
        let mut d = self
            .image(p.image)
            .map(|i| layout(t, i.bitmap(), c))
            .unwrap_or_default();
        d.image = p.image;
        if d.placement == 0 {
            d.placement = p.internal;
        }
        d
    }

    fn draws(&self, t: &Terminal) -> Vec<Draw> {
        let mut draws = Vec::with_capacity(self.placements.len());
        // A stack of direct placements needs only one anchor. Search
        // backward to preserve the last match used by the general index.
        if let Some(first) = self.placements.first() {
            let pin = first.pin;
            if pin != 0 && self.placements.iter().all(|p| p.pin == pin && p.cmd.get(b'P') == 0) {
                let anchor = |row: &crate::Row| {
                    row.cells.storage.expanded.get()?.iter().rposition(|c| c.annotation.pin == pin)
                };
                let location = (0..t.rows as usize).rev()
                    .find_map(|y| anchor(&t.grid[y]).map(|x| (x as i32, y as i32)))
                    .or_else(|| t.history.iter().rev().enumerate()
                        .find_map(|(i, row)| anchor(row).map(|x| (x as i32, -1 - i as i32))));
                for p in &self.placements {
                    let mut d = self.draw(t, p);
                    d.locate(t, location);
                    draws.push(d);
                }
                return draws;
            }
        }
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
                if let Some(cells) = r.cells.storage.expanded.get() {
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
            draws.push(self.draw(t, p));
        }
        // Resolve from roots on each read. Replacing a named parent can put it
        // after its children in insertion order and outside the viewport.
        let mut origins = std::collections::BTreeMap::new();
        let relative = self.placements.iter().any(|p| p.cmd.get(b'P') != 0);
        if relative && draws.iter().any(|d| d.virtual_image) {
            for (index, tile) in t.virtual_tiles(self, &draws) {
                if let Some((x, y)) = tile.clip {
                    let origin = origins
                        .entry(self.placements[index].key())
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
            for p in &self.placements {
                if let Some(pos) = position(p.pin) {
                    origins.entry(p.key()).or_insert(pos);
                }
                parents.insert(p.key(), p);
            }
        }
        for (p, d) in self.placements.iter().zip(&mut draws) {
            let max_depth = if relative { 8 } else { 0 };
            let mut location = position(p.pin);
            let mut node = p;
            let (mut dx, mut dy) = (0i64, 0i64);
            for _ in 0..max_depth {
                let key = node.parent();
                if key.0 == 0 {
                    break;
                }
                dx += node.cmd.get(b'H') as i32 as i64;
                dy += node.cmd.get(b'V') as i32 as i64;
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
                node = parent;
            }
            d.locate(t, location);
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
            limit: self.rasters.as_ref()?.data.limit,
            decoded_bytes: b.images.iter().map(|img| img.cost()).sum(),
            pending_bytes: b.pending.as_ref().map_or(0, |(_, data)| data.len()),
            images: b.images.len(),
            frames: b.images.iter().map(|img| img.frames.len()).sum(),
            placements: b.placements.len(),
        })
    }
}
