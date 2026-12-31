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
        let i = wrap::frame_insert(c.get(b'r') as u64, self.frames.len() as u64) as usize;
        c.set(b'r', (i + 1) as i64);
        if i == self.frames.len() {
            if !wrap::frame_storage(
                self.frames.len() as u64, self.bitmap().rgba.len() as u64, available as u64,
            ) {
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
            *gap = wrap::frame_gap(c.get(b'z'));
        }
        Ok(())
    }

    pub(super) fn compose(&mut self, c: &Command) -> Result<()> {
        let (r, d) = (c.get(b'r') as usize, c.get(b'c') as usize);
        if !wrap::frame_number(r as u64, self.frames.len() as u64) {
            return Err("ENOENT: source frame not found");
        }
        if !wrap::frame_number(d as u64, self.frames.len() as u64) {
            return Err("ENOENT: destination frame not found");
        }
        let (w, h) = (self.bitmap().width, self.bitmap().height);
        let (x, y, sx, sy) = (c.get(b'x'), c.get(b'y'), c.get(b'X'), c.get(b'Y'));
        let width = wrap::compose_extent(c.get(b'w'), w);
        let height = wrap::compose_extent(c.get(b'h'), h);
        if !wrap::frame_inside(x, width, w) || !wrap::frame_inside(y, height, h) {
            return Err("EINVAL: destination rectangle out of bounds");
        }
        if !wrap::frame_inside(sx, width, w) || !wrap::frame_inside(sy, height, h) {
            return Err("EINVAL: source rectangle out of bounds");
        }
        if r == d && wrap::frame_overlap(x, sx, width) && wrap::frame_overlap(y, sy, height) {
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
        if wrap::frame_number(n as u64, self.frames.len() as u64) && c.get(b'z') != 0 {
            self.frames[n - 1].1 = wrap::frame_gap(c.get(b'z'));
        }
        let current = wrap::select_frame(self.current as u32, c.get(b'c'), self.frames.len() as u32);
        if current as usize != self.current {
            self.current = current as usize;
            self.elapsed = 0;
        }
        let next = c.get(b's');
        if wrap::playback_state(next) {
            if wrap::restart_clock(self.state as u32, next) {
                self.elapsed = 0;
            }
            // A state command restarts the loop counter even when the
            // requested state matches the current one. A limit alone does not.
            self.completed = 0;
            self.state = next as u8;
        }
        self.loops = wrap::loop_setting(self.loops, c.get(b'v'));
    }

    pub(super) fn delete_frame(&mut self, n: usize) {
        let count = self.frames.len();
        if !wrap::removable_frame(count as u64) {
            return;
        }
        let index = wrap::frame_delete(n as u64, count as u64) as usize;
        self.frames.remove(index);
        // Ghostty stores the root separately. Its removal index is relative
        // to the extra frames, with slot zero also used for root promotion.
        let slot = wrap::frame_slot(index as u64);
        assert!(!self.frames.is_empty());
        let (current, reset) =
            wrap::frame_after_delete(self.current as u64, self.frames.len() as u64, slot);
        self.current = current as usize;
        if reset {
            self.elapsed = 0;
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
        let bank = &mut engine.data.banks[active];
        for image in &mut bank.images {
            if wrap::animation_running(image.state as u64, image.frames.len() as u64)
                && bank.placements.iter().any(|p| p.image == image.id)
            {
                let (updated, delay) = image.tick(elapsed_ms);
                changed |= updated;
                if let Some(ms) = delay {
                    earliest = Some(wrap::first_deadline(earliest.unwrap_or(ms), ms));
                }
            }
        }
        if changed {
            engine.invalidate();
            self.dirty.reset(self.rows);
        }
        (changed, earliest)
    }
}
