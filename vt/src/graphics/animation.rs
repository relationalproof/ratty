//! Frame timing is driven by the caller's elapsed time, without a wall clock.
use super::{Bitmap, Command, Terminal, blend, kitty::Image};

type Result<T> = std::result::Result<T, &'static str>;

fn composite(
    dest: &mut Bitmap,
    source: &Bitmap,
    src: (u32, u32),
    dst: (u32, u32),
    size: (u32, u32),
    replace: bool,
) {
    let pixels = std::sync::Arc::make_mut(&mut dest.rgba);
    for y in 0..size.1 {
        for x in 0..size.0 {
            let i = ((src.1 + y) * source.width + src.0 + x) as usize * 4;
            let j = ((dst.1 + y) * dest.width + dst.0 + x) as usize * 4;
            let d = &mut pixels[j..j + 4];
            let s = &source.rgba[i..i + 4];
            if replace {
                d.copy_from_slice(s);
            } else {
                blend(d, s);
            }
        }
    }
}

impl Image {
    pub fn bitmap(&self) -> &Bitmap {
        &self.frames[self.current].0
    }
    pub fn cost(&self) -> usize {
        self.frames.len() * self.bitmap().rgba.len()
    }

    pub(super) fn frame(
        &mut self,
        c: &mut Command,
        source: Bitmap,
        available: usize,
    ) -> Result<()> {
        let (w, h) = (self.bitmap().width, self.bitmap().height);
        if source.width > w || source.height > h {
            return Err("EINVAL: frame dimensions exceed image");
        }
        let n = c.get(b'r') as usize;
        let i = if n == 0 {
            self.frames.len()
        } else {
            (n - 1).min(self.frames.len())
        };
        c.set(b'r', (i + 1) as i64);
        if i == self.frames.len() {
            if self.frames.len() >= 1024 || self.bitmap().rgba.len() > available {
                return Err("ENOSPC: animation frame storage full");
            }
            let base = c.get(b'c') as usize;
            let canvas = if base == 0 {
                let color = c.get(b'Y').to_be_bytes();
                Bitmap {
                    width: w,
                    height: h,
                    rgba: color.repeat(w as usize * h as usize).into(),
                }
            } else {
                self.frames
                    .get(base - 1)
                    .ok_or("EINVAL: base frame not found")?
                    .0
                    .clone()
            };
            self.frames.push((canvas, 40));
        }
        let (dst, gap) = &mut self.frames[i];
        let (x, y) = (c.get(b'x'), c.get(b'y'));
        let size = (
            wrap::clipped_span(x, source.width, w),
            wrap::clipped_span(y, source.height, h),
        );
        composite(dst, &source, (0, 0), (x, y), size, c.get(b'X') == 1);
        if i == self.current {
            self.elapsed = 0;
        }
        if c.get(b'z') != 0 {
            *gap = (c.get(b'z') as i32).max(0) as u32;
        }
        Ok(())
    }

    pub(super) fn compose(&mut self, c: &Command) -> Result<()> {
        let (r, d) = (c.get(b'r') as usize, c.get(b'c') as usize);
        if r == 0 || r > self.frames.len() {
            return Err("ENOENT: source frame not found");
        }
        if d == 0 || d > self.frames.len() {
            return Err("ENOENT: destination frame not found");
        }
        let (w, h) = (self.bitmap().width, self.bitmap().height);
        let (x, y, sx, sy) = (c.get(b'x'), c.get(b'y'), c.get(b'X'), c.get(b'Y'));
        let width = if c.get(b'w') == 0 { w } else { c.get(b'w') };
        let height = if c.get(b'h') == 0 { h } else { c.get(b'h') };
        if width > w.saturating_sub(x) || height > h.saturating_sub(y) {
            return Err("EINVAL: destination rectangle out of bounds");
        }
        if width > w.saturating_sub(sx) || height > h.saturating_sub(sy) {
            return Err("EINVAL: source rectangle out of bounds");
        }
        if r == d && x.abs_diff(sx) < width && y.abs_diff(sy) < height {
            return Err("EINVAL: source and destination rectangles overlap");
        }
        let src = self.frames[r - 1].0.clone();
        composite(
            &mut self.frames[d - 1].0,
            &src,
            (sx, sy),
            (x, y),
            (width, height),
            c.get(b'C') == 1,
        );
        Ok(())
    }

    pub(super) fn control(&mut self, c: &Command) {
        let n = c.get(b'r') as usize;
        if n > 0 && n <= self.frames.len() && c.get(b'z') != 0 {
            self.frames[n - 1].1 = (c.get(b'z') as i32).max(0) as u32;
        }
        let current = wrap::select_frame(self.current as u32, c.get(b'c'), self.frames.len() as u32);
        if current as usize != self.current {
            self.current = current as usize;
            self.elapsed = 0;
        }
        let next = c.get(b's');
        if (1..=3).contains(&next) {
            if wrap::restart_clock(self.state as u32, next) {
                self.elapsed = 0;
            }
            // A state command restarts the loop counter even when the
            // requested state matches the current one. A limit alone does not.
            self.completed = 0;
            self.state = next as u8;
        }
        if c.get(b'v') != 0 {
            self.loops = c.get(b'v') - 1;
        }
    }

    pub(super) fn delete_frame(&mut self, n: usize) {
        let count = self.frames.len();
        if count <= 1 {
            return;
        }
        let index = n.clamp(1, count) - 1;
        self.frames.remove(index);
        // Ghostty stores the root separately. Its removal index is relative
        // to the extra frames, with slot zero also used for root promotion.
        let slot = index.saturating_sub(1);
        if self.current >= self.frames.len() || self.current == slot {
            self.current = self.current.min(self.frames.len() - 1);
            self.elapsed = 0;
        } else if slot < self.current {
            self.current -= 1;
        }
    }

    fn tick(&mut self, ms: u32) -> (bool, Option<u32>) {
        if self.frames.iter().all(|frame| frame.1 == 0) {
            return (false, None);
        }
        if wrap::loops_exhausted(self.completed, self.loops) {
            return (false, None);
        }
        self.elapsed = wrap::frame_elapsed(self.elapsed, ms);
        let delay = wrap::frame_delay(self.frames[self.current].1, self.elapsed);
        if delay != 0 {
            return (false, Some(delay));
        }
        // A late repaint starts a new display interval. Skip gapless frames
        // but never skip a visible frame just because the renderer was late.
        let count = self.frames.len() as u32;
        let mut index = self.current as u32;
        for _ in 0..count {
            assert!(index < count);
            let next = wrap::next_frame(index, count, self.state != 2);
            if next == index {
                return (false, None);
            }
            if next == 0 {
                self.completed = wrap::complete_loop(self.completed);
                if wrap::loops_exhausted(self.completed, self.loops) {
                    return (false, None);
                }
            }
            if self.frames[next as usize].1 != 0 {
                let changed = self.current != next as usize;
                self.current = next as usize;
                self.elapsed = 0;
                return (changed, Some(self.frames[self.current].1));
            }
            index = next;
        }
        (false, None)
    }
}

impl Terminal {
    /// Advance animation on the active screen. Return true when a frame changed.
    pub fn tick_images(&mut self, elapsed_ms: u32) -> bool {
        self.tick_images_with_delay(elapsed_ms).0
    }

    /// Advance all placed animations once and return the earliest positive
    /// delay in milliseconds. None means no timer is needed until new input.
    pub fn tick_images_with_delay(&mut self, elapsed_ms: u32) -> (bool, Option<u32>) {
        let mut earliest: Option<u32> = None;
        let active = self.is_alternate() as usize;
        let Some(engine) = self.rasters.as_mut() else {
            return (false, None);
        };
        let mut changed = false;
        let bank = &mut engine.banks[active];
        for image in &mut bank.images {
            if image.state != 1 && image.frames.len() > 1
                && bank.placements.iter().any(|p| p.image == image.id)
            {
                let (updated, delay) = image.tick(elapsed_ms);
                changed |= updated;
                if let Some(ms) = delay {
                    earliest = Some(earliest.unwrap_or(ms).min(ms));
                }
            }
        }
        if changed {
            self.dirty.reset(self.rows);
        }
        (changed, earliest)
    }
}
