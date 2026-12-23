//! ABI structs with pointers stay private. Public results own all buffer data.
use super::{Bytes, Error, Handle, Terminal, check};
use std::{mem::MaybeUninit, slice};

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct State {
    pub cols: u16,
    pub rows: u16,
    pub x: u16,
    pub y: u16,
    pub snapshot_version: u16,
    pub visible: u8,
    pub pending_wrap: u8,
    pub alternate: u8,
    pub keyboard_flags: u8,
    pub history: u32,
    pub images: usize,
    pub placements: usize,
    pub frames: usize,
    pub decoded_bytes: usize,
    pub pending_bytes: usize,
}

#[repr(C)]
struct RawCell {
    text: Bytes,
    fg: u32,
    bg: u32,
    underline_color: u32,
    flags: u16,
    kind: u8,
    underline: u8,
    wrapped: u8,
}

#[derive(Debug)]
pub struct Cell {
    pub text: String,
    pub fg: u32,
    pub bg: u32,
    pub underline_color: u32,
    pub flags: u16,
    pub kind: u8,
    pub underline: u8,
    pub wrapped: bool,
}

#[repr(C)]
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[repr(C)]
struct RawFrame {
    pixels: Bytes,
    damage: *const Rect,
    count: usize,
    stride: u32,
}

#[derive(Debug)]
pub struct Frame {
    pub pixels: Vec<u8>,
    pub damage: Vec<Rect>,
    pub stride: u32,
}

unsafe extern "C" {
    fn ratty_v1_state(t: Handle, out: *mut State) -> i32;
    fn ratty_v1_cell(t: Handle, x: u16, y: i32, out: *mut RawCell) -> i32;
    fn ratty_v1_dirty_rows(t: Handle, out: *mut Bytes) -> i32;
    fn ratty_v1_image_limit(t: Handle, limit: usize) -> i32;
    fn ratty_v1_tick(t: Handle, ms: u32, changed: *mut u8) -> i32;
    fn ratty_v1_paint(t: Handle, w: u32, h: u32, out: *mut Bytes) -> i32;
    fn ratty_v1_repaint(t: Handle, w: u32, h: u32, low: i32, high: i32, out: *mut RawFrame) -> i32;
    fn ratty_v1_drop_surface(t: Handle) -> i32;
}

impl Terminal {
    pub fn state(&mut self) -> Result<State, Error> {
        let mut out = MaybeUninit::uninit();
        // ABI 1 writes the whole result on success.
        unsafe {
            check(ratty_v1_state(self.0.as_ptr(), out.as_mut_ptr()))?;
            Ok(out.assume_init())
        }
    }

    pub fn cell(&mut self, x: u16, y: i32) -> Result<Cell, Error> {
        let mut out = MaybeUninit::uninit();
        // Copy text before the next call can reuse the session's buffer.
        let (c, bytes) = unsafe {
            check(ratty_v1_cell(self.0.as_ptr(), x, y, out.as_mut_ptr()))?;
            let c = out.assume_init();
            let bytes = c.text.copy();
            (c, bytes)
        };
        Ok(Cell {
            text: String::from_utf8(bytes).map_err(|_| Error(1))?,
            fg: c.fg,
            bg: c.bg,
            underline_color: c.underline_color,
            flags: c.flags,
            kind: c.kind,
            underline: c.underline,
            wrapped: c.wrapped != 0,
        })
    }

    pub fn dirty_rows(&mut self) -> Result<Vec<u16>, Error> {
        let bytes = self.read(|t, out| unsafe { ratty_v1_dirty_rows(t, out) })?;
        Ok(bytes
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect())
    }

    pub fn image_limit(&mut self, limit: usize) -> Result<(), Error> {
        check(unsafe { ratty_v1_image_limit(self.0.as_ptr(), limit) })
    }

    pub fn tick(&mut self, ms: u32) -> Result<bool, Error> {
        let mut flag = 0;
        check(unsafe { ratty_v1_tick(self.0.as_ptr(), ms, &mut flag) })?;
        Ok(flag != 0)
    }

    pub fn paint(&mut self, w: u32, h: u32) -> Result<Vec<u8>, Error> {
        self.read(|t, out| unsafe { ratty_v1_paint(t, w, h, out) })
    }

    pub fn repaint(&mut self, w: u32, h: u32, low: i32, high: i32) -> Result<Frame, Error> {
        let mut out = MaybeUninit::uninit();
        // The exclusive borrow protects both ABI arrays while copying.
        unsafe {
            check(ratty_v1_repaint(
                self.0.as_ptr(),
                w,
                h,
                low,
                high,
                out.as_mut_ptr(),
            ))?;
            let frame = out.assume_init();
            let damage = if frame.count == 0 {
                Vec::new()
            } else {
                slice::from_raw_parts(frame.damage, frame.count).to_vec()
            };
            Ok(Frame {
                pixels: frame.pixels.copy(),
                damage,
                stride: frame.stride,
            })
        }
    }

    pub fn drop_surface(&mut self) -> Result<(), Error> {
        check(unsafe { ratty_v1_drop_surface(self.0.as_ptr()) })
    }
}
