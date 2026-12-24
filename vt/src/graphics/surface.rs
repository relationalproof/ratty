//! Retained transparent image layers. Damage is independent of text row tracking.
use super::{Bitmap, Draw, MAX_BYTES, Terminal, blend, metrics, size};
use std::ops::RangeInclusive;
use std::sync::{Arc, Weak};

/// An inclusive origin and a positive extent in surface pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    // Projection and damage clipping guarantee the whole span lies in the
    // output. Both the clear and blend paths use the same byte calculation.
    fn row(self, y: u32, stride: u32, bytes: usize) -> std::ops::Range<usize> {
        let first = y * stride + self.x;
        let pixels = (bytes / 4) as u32;
        assert!(first + self.width <= pixels && pixels <= 16_777_216);
        let (a, b) = wrap::rgba_span(first, self.width, pixels);
        a as usize..b as usize
    }

    fn right(self) -> u32 {
        self.x + self.width
    }
    fn bottom(self) -> u32 {
        self.y + self.height
    }
    fn intersection(self, other: Self) -> Option<Self> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        if x >= right || y >= bottom {
            return None;
        }
        Some(Self {
            x,
            y,
            width: right - x,
            height: bottom - y,
        })
    }

    fn union(self, other: Self) -> Self {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Self {
            x,
            y,
            width: self.right().max(other.right()) - x,
            height: self.bottom().max(other.bottom()) - y,
        }
    }
}

#[derive(PartialEq, Eq)]
struct Projection {
    draw: Draw,
    left: i64,
    top: i64,
    bounds: Rect,
}

impl Projection {
    fn new(d: Draw, (cw, ch): (u32, u32), w: u32, h: u32) -> Option<Self> {
        let left = d.col as i64 * cw as i64 + d.offset_x as i64;
        let top = d.row as i64 * ch as i64 + d.offset_y as i64;
        let mut x = left.max(0);
        let mut y = top.max(0);
        let mut right = (left + d.width as i64).min(w as i64);
        let mut bottom = (top + d.height as i64).min(h as i64);
        if let Some((col, row)) = d.clip {
            let a = col as i64 * cw as i64;
            let b = row as i64 * ch as i64;
            x = x.max(a);
            y = y.max(b);
            right = right.min(a + cw as i64);
            bottom = bottom.min(b + ch as i64);
        }
        if right <= x || bottom <= y || d.source_width == 0 || d.source_height == 0 {
            return None;
        }
        let bounds = Rect {
            x: x as u32,
            y: y as u32,
            width: (right - x) as u32,
            height: (bottom - y) as u32,
        };
        Some(Self {
            draw: d,
            left,
            top,
            bounds,
        })
    }

    fn paint(&self, bitmap: &Bitmap, area: Rect, stride: u32, out: &mut [u8]) {
        let d = &self.draw;
        let start = (area.x as i64 - self.left) as u64 * d.source_width as u64;
        // Start at the exact clipped source coordinate. Advance the quotient
        // and remainder together so downscaling and fractional zoom never drift.
        let width = d.width as u64;
        let first = (start / width) as usize;
        let phase = start % width;
        let step = (d.source_width as u64 / width) as usize;
        let fraction = d.source_width as u64 % width;
        for y in area.y..area.bottom() {
            let sy = d.source_y as u64
                + (y as i64 - self.top) as u64 * d.source_height as u64 / d.height as u64;
            let base = (sy * bitmap.width as u64 + d.source_x as u64) as usize;
            let range = area.row(y, stride, out.len());
            let row = &mut out[range];
            let mut column = base + first;
            let mut error = phase;
            for dst in row.chunks_exact_mut(4) {
                let from = column * 4;
                blend(dst, &bitmap.rgba[from..from + 4]);
                error += fraction;
                let carry = error >= width;
                error -= if carry { width } else { 0 };
                column += step + carry as usize;
            }
        }
    }
}

fn projections(
    t: &Terminal,
    width: u32,
    height: u32,
    layers: RangeInclusive<i32>,
) -> impl Iterator<Item = Projection> {
    let cell = metrics(t);
    t.image_tiles()
        .into_iter()
        .filter(move |d| d.visible && layers.contains(&d.z))
        .filter_map(move |d| Projection::new(d, cell, width, height))
}

impl Terminal {
    /// Blend one inclusive range of z layers into an existing RGBA8 surface.
    pub fn paint_images(
        &self,
        width: u32,
        height: u32,
        output: &mut [u8],
        layers: RangeInclusive<i32>,
    ) -> bool {
        if size(width, height, MAX_BYTES) != Some(output.len()) {
            return false;
        }
        for p in projections(self, width, height, layers) {
            p.paint(self.image(p.draw.image).unwrap(), p.bounds, width, output);
        }
        true
    }
}

struct Layer {
    projection: Projection,
    // A weak reference detects copy-on-write edits without retaining evicted pixels.
    pixels: Weak<Vec<u8>>,
}

impl Layer {
    fn unchanged(&self, other: &Self) -> bool {
        self.projection == other.projection && self.pixels.ptr_eq(&other.pixels)
    }
}

/// An image-only RGBA8 layer. Allocate a new surface when its pixel size changes.
pub struct ImageSurface {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
    previous: Vec<Layer>,
    damage: Vec<Rect>,
    initialized: bool,
}

impl ImageSurface {
    pub fn new(width: u32, height: u32) -> Option<Self> {
        let pixels = vec![0; size(width, height, MAX_BYTES)?];
        Some(Self {
            width,
            height,
            pixels,
            previous: Vec::new(),
            damage: Vec::new(),
            initialized: false,
        })
    }
    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Update the transparent layer and return disjoint rectangles for upload.
    /// The first call reports the entire surface, including uncovered pixels.
    pub fn repaint(&mut self, t: &Terminal, layers: RangeInclusive<i32>) -> &[Rect] {
        // Keep the common prefix in place. An unchanged frame needs no
        // temporary layer list, even when many placements are visible.
        let mut start = 0;
        let mut next = Vec::new();
        for projection in projections(t, self.width, self.height, layers) {
            let pixels = Arc::downgrade(&t.image(projection.draw.image).unwrap().rgba);
            let layer = Layer { projection, pixels };
            if next.is_empty()
                && start < self.previous.len()
                && self.previous[start].unchanged(&layer)
            {
                start += 1;
            } else {
                next.push(layer);
            }
        }
        let full = Rect {
            x: 0,
            y: 0,
            width: self.width,
            height: self.height,
        };
        self.damage.clear();
        if !self.initialized {
            self.initialized = true;
            self.damage.push(full);
        } else if start == self.previous.len() && next.is_empty() {
            return &self.damage;
        } else {
            let old = &self.previous[start..];
            let end = old
                .iter()
                .rev()
                .zip(next.iter().rev())
                .take_while(|(a, b)| a.unchanged(b))
                .count();
            let before = &old[..old.len() - end];
            let after = &next[..next.len() - end];
            for i in 0..before.len().max(after.len()) {
                if before.len() == after.len() && before[i].unchanged(&after[i]) {
                    continue;
                }
                for layer in [before.get(i), after.get(i)].into_iter().flatten() {
                    damage(&mut self.damage, layer.projection.bounds, full);
                }
            }
        }
        if start == 0 {
            self.previous = next;
        } else {
            self.previous.truncate(start);
            self.previous.extend(next);
        }
        for &area in &self.damage {
            for y in area.y..area.bottom() {
                let range = area.row(y, self.width, self.pixels.len());
                self.pixels[range].fill(0);
            }
            for layer in &self.previous {
                let p = &layer.projection;
                if let Some(clip) = area.intersection(p.bounds) {
                    p.paint(
                        t.image(p.draw.image).unwrap(),
                        clip,
                        self.width,
                        &mut self.pixels,
                    );
                }
            }
        }
        &self.damage
    }
}

fn damage(regions: &mut Vec<Rect>, mut area: Rect, full: Rect) {
    // A union can touch an earlier rectangle. Restart to prevent double blending.
    while let Some(i) = regions.iter().position(|r| r.intersection(area).is_some()) {
        area = area.union(regions.swap_remove(i));
    }
    if !wrap::can_append_damage(regions.len() as u64) {
        regions.clear();
        area = full;
    }
    regions.push(area);
}

#[test]
fn clipped_sampling_matches_direct_division() {
    let bitmap = Bitmap {
        width: 68,
        height: 1,
        rgba: Arc::new((0..68).flat_map(|x| [x, 0, 0, 255]).collect()),
    };
    for source_width in 1..=65 {
        for width in (1..=65).chain([u32::MAX]) {
            // Start inside the source bitmap, clip the left edge at the
            // viewport, then repaint only the damaged suffix of the row.
            let draw = Draw {
                col: -((width / 3) as i32),
                width,
                height: 1,
                source_x: 3,
                source_width,
                source_height: 1,
                ..Draw::default()
            };
            let projection = Projection::new(draw, (1, 1), 67, 1).unwrap();
            let right = projection.bounds.right();
            let x = right / 4;
            let mut out = [0; 67 * 4];
            projection.paint(&bitmap, Rect { x, y: 0, width: right - x, height: 1 }, 67, &mut out);
            for (i, pixel) in out.chunks_exact(4).enumerate() {
                if (x..right).contains(&(i as u32)) {
                    let pos = (i as u64 + (width / 3) as u64) * source_width as u64;
                    assert_eq!(pixel, &[3 + (pos / width as u64) as u8, 0, 0, 255]);
                } else {
                    assert_eq!(pixel, &[0; 4]);
                }
            }
        }
    }
}
