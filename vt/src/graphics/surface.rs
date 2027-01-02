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
        let (x, width) = wrap::intersection_span(self.x, other.x, self.right(), other.right());
        let (y, height) = wrap::intersection_span(self.y, other.y, self.bottom(), other.bottom());
        (width > 0 && height > 0).then_some(Self { x, y, width, height })
    }

    fn union(self, other: Self) -> Self {
        let (x, width) = wrap::union_span(self.x, other.x, self.right(), other.right());
        let (y, height) = wrap::union_span(self.y, other.y, self.bottom(), other.bottom());
        Self { x, y, width, height }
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
        if right <= x || bottom <= y || !wrap::source_area(d.source_width, d.source_height) {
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
        let source_y = |y: u32| {
            d.source_y as u64
                + (y as i64 - self.top) as u64 * d.source_height as u64 / d.height as u64
        };
        let mut y = area.y;
        while y < area.bottom() {
            let sy = source_y(y);
            let base = (sy * bitmap.width as u64 + d.source_x as u64) as usize;
            let range = area.row(y, stride, out.len());
            // Vertical scaling can sample one source row several times.
            // Compare the underlying pixels before blending so translucent
            // layers still respect differences in the destination.
            let mut end = y + 1;
            if wrap::vertical_zoom(d.height, d.source_height) {
                while end < area.bottom() && source_y(end) == sy {
                    let next = area.row(end, stride, out.len());
                    if out[range.clone()] != out[next] {
                        break;
                    }
                    end += 1;
                }
            }
            let row = &mut out[range.clone()];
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
            y += 1;
            while y < end {
                let next = area.row(y, stride, out.len());
                out.copy_within(range.clone(), next.start);
                y += 1;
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
    layers: RangeInclusive<i32>,
    observed: Option<Arc<()>>,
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
            layers: i32::MIN..=i32::MAX,
            observed: None,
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
    #[inline]
    pub fn repaint(&mut self, t: &Terminal, layers: RangeInclusive<i32>) -> &[Rect] {
        if self.unchanged(t) && self.layers == layers {
            return &[];
        }
        // A selection made before graphics are enabled still applies later.
        self.layers = layers;
        self.update(t)
    }

    /// Repaint the last requested layer range, or all layers on a new surface.
    #[inline]
    pub fn repaint_last(&mut self, t: &Terminal) -> &[Rect] {
        if self.unchanged(t) { &[] } else { self.update(t) }
    }

    #[inline]
    fn unchanged(&self, t: &Terminal) -> bool {
        match (&t.rasters, &self.observed) {
            (Some(engine), Some(revision)) => Arc::ptr_eq(revision, &engine.revision),
            (None, None) => self.initialized,
            _ => false,
        }
    }

    #[inline(never)]
    fn update(&mut self, t: &Terminal) -> &[Rect] {
        self.damage.clear();
        self.observed = t.rasters.as_ref().map(|engine| engine.revision.clone());
        // Keep the common prefix in place. An unchanged frame needs no
        // temporary layer list, even when many placements are visible.
        let mut start = 0;
        let mut next = Vec::new();
        for projection in projections(t, self.width, self.height, self.layers.clone()) {
            let pixels = &t.image(projection.draw.image).unwrap().rgba;
            // The existing weak reference prevents address reuse, even if
            // the old bitmap was evicted or detached by a copy-on-write edit.
            if next.is_empty()
                && start < self.previous.len()
                && self.previous[start].pixels.as_ptr() == Arc::as_ptr(pixels)
                && self.previous[start].projection == projection
            {
                start += 1;
            } else {
                next.push(Layer { projection, pixels: Arc::downgrade(pixels) });
            }
        }
        let full = Rect {
            x: 0,
            y: 0,
            width: self.width,
            height: self.height,
        };
        if !self.initialized {
            self.initialized = true;
            self.damage.push(full);
        } else if wrap::unchanged_layers(start as u64, self.previous.len() as u64, next.len() as u64) {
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
                if wrap::paired_layer(before.len() as u64, after.len() as u64, i as u64)
                    && before[i].unchanged(&after[i])
                {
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

#[cfg(test)]
mod tests;
