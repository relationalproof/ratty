//! C ABI v1. Callers serialize access and provide live, non-overlapping buffers.
//! The handle owns all returned byte storage. No Rust enum crosses the ABI.
#[cfg(target_arch = "wasm32")]
mod wasm;

use ratty_vt::graphics::ImageSurface;
use ratty_vt::{CellKind, Color, SNAPSHOT_VERSION, SnapshotError, Terminal, input::*};
use std::mem::MaybeUninit;
use std::panic::{AssertUnwindSafe, catch_unwind};

const INVALID: i32 = 1;
const VERSION: i32 = 2;
const LIMIT: i32 = 3;
const RESIZE_REJECTED: i32 = 4;
const PANIC: i32 = 5;
type Out<'a, T> = Option<&'a mut MaybeUninit<T>>;
type Handle<'a> = Option<&'a mut Ratty>;

pub struct Ratty {
    term: Terminal,
    mouse: MouseEncoder,
    bytes: Vec<u8>,
    surface: Option<ImageSurface>,
    damage: Vec<Rect>,
    poisoned: bool,
}

#[repr(C)]
pub struct Bytes {
    data: *const u8,
    len: usize,
}

impl From<&[u8]> for Bytes {
    fn from(data: &[u8]) -> Self {
        Self {
            data: data.as_ptr(),
            len: data.len(),
        }
    }
}

#[repr(C)]
pub struct State {
    cols: u16,
    rows: u16,
    x: u16,
    y: u16,
    snapshot_version: u16,
    visible: u8,
    pending_wrap: u8,
    alternate: u8,
    keyboard_flags: u8,
    history: u32,
    images: usize,
    placements: usize,
    frames: usize,
    decoded_bytes: usize,
    pending_bytes: usize,
}

#[repr(C)]
pub struct Cell {
    text: Bytes,
    fg: u32,
    bg: u32,
    underline_color: u32,
    flags: u16,
    kind: u8,
    underline: u8,
    wrapped: u8,
}

fn status(e: SnapshotError) -> i32 {
    match e {
        SnapshotError::UnsupportedVersion => VERSION,
        SnapshotError::TooLarge => LIMIT,
        SnapshotError::Invalid => INVALID,
    }
}

// The caller guarantees readable storage for the duration of this call.
// Empty C arrays may be represented by a null pointer.
unsafe fn input<'a>(data: *const u8, len: usize) -> Result<&'a [u8], i32> {
    if len == 0 {
        return Ok(&[]);
    }
    if data.is_null() || len > isize::MAX as usize {
        return Err(INVALID);
    }
    Ok(unsafe { std::slice::from_raw_parts(data, len) })
}

fn create(out: Out<*mut Ratty>, f: impl FnOnce() -> Result<Terminal, i32>) -> i32 {
    let Some(out) = out else {
        return INVALID;
    };
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(term)) => {
            out.write(Box::into_raw(Box::new(Ratty {
                term,
                mouse: MouseEncoder::default(),
                bytes: Vec::new(),
                surface: None,
                damage: Vec::new(),
                poisoned: false,
            })));
            0
        }
        Ok(Err(e)) => e,
        Err(_) => PANIC,
    }
}

// Check the output before consuming events or mutating any terminal state.
fn call<T>(t: Handle, out: Out<T>, f: impl FnOnce(&mut Ratty) -> Result<T, i32>) -> i32 {
    let (Some(t), Some(out)) = (t, out) else {
        return INVALID;
    };
    if t.poisoned {
        return PANIC;
    }
    match catch_unwind(AssertUnwindSafe(|| f(t))) {
        Ok(Ok(value)) => {
            out.write(value);
            0
        }
        Ok(Err(e)) => e,
        Err(_) => {
            t.poisoned = true;
            PANIC
        }
    }
}

fn bytes(t: Handle, out: Out<Bytes>, f: impl FnOnce(&mut Ratty) -> Result<Vec<u8>, i32>) -> i32 {
    call(t, out, |h| {
        h.bytes = f(h)?;
        Ok(h.bytes.as_slice().into())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn ratty_abi_version() -> u32 {
    1
}
#[unsafe(no_mangle)]
pub extern "C" fn ratty_v1_reader_version() -> u16 {
    SNAPSHOT_VERSION
}

#[unsafe(no_mangle)]
pub extern "C" fn ratty_v1_new(cols: u16, rows: u16, history: usize, out: Out<*mut Ratty>) -> i32 {
    create(out, || Terminal::new(cols, rows, history).ok_or(INVALID))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ratty_v1_restore(
    data: *const u8,
    len: usize,
    out: Out<*mut Ratty>,
) -> i32 {
    create(out, || {
        Terminal::restore(unsafe { input(data, len)? }).map_err(status)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ratty_v1_free(t: *mut Ratty) {
    if !t.is_null() {
        // Only the unique pointer returned by create may be freed here.
        unsafe {
            drop(Box::from_raw(t));
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ratty_v1_snapshot(t: Handle, reader: u16, limit: usize, out: Out<Bytes>) -> i32 {
    bytes(t, out, |h| {
        h.term.snapshot_for_reader(reader, limit).map_err(status)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ratty_v1_feed(
    t: Handle,
    data: *const u8,
    len: usize,
    out: Out<usize>,
) -> i32 {
    call(t, out, |h| {
        let data = unsafe { input(data, len)? };
        let n = h.term.feed(data);
        if n > 0 {
            h.mouse.reset();
        }
        Ok(n)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn ratty_v1_resize(t: Handle, cols: u16, rows: u16, w: u32, h: u32) -> i32 {
    call(t, Some(&mut MaybeUninit::uninit()), |handle| {
        if !handle.term.resize_with_pixels(cols, rows, w, h) {
            return Err(RESIZE_REJECTED);
        }
        handle.mouse.reset();
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn ratty_v1_state(t: Handle, out: Out<State>) -> i32 {
    call(t, out, |h| {
        let t = &h.term;
        let cursor = t.cursor();
        let (cols, rows) = t.dimensions();
        let usage = t.image_usage();
        Ok(State {
            cols,
            rows,
            x: cursor.x,
            y: cursor.y,
            snapshot_version: t.snapshot_version(),
            visible: cursor.visible as u8,
            pending_wrap: cursor.pending as u8,
            alternate: t.is_alternate() as u8,
            keyboard_flags: t.keyboard_flags(),
            history: t.history().len() as u32,
            images: usage.as_ref().map_or(0, |i| i.images),
            placements: usage.as_ref().map_or(0, |i| i.placements),
            frames: usage.as_ref().map_or(0, |i| i.frames),
            decoded_bytes: usage.as_ref().map_or(0, |i| i.decoded_bytes),
            pending_bytes: usage.as_ref().map_or(0, |i| i.pending_bytes),
        })
    })
}

fn color(c: Color) -> u32 {
    match c {
        Color::Default => 256,
        Color::Indexed(n) => n as u32,
        Color::Rgb(r, g, b) => u32::from_be_bytes([1, r, g, b]),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ratty_v1_cell(t: Handle, x: u16, y: i32, out: Out<Cell>) -> i32 {
    call(t, out, |h| {
        let t = &h.term;
        if x >= t.dimensions().0 {
            return Err(INVALID);
        }
        let row = if y >= 0 {
            t.viewport().get(y as usize)
        } else {
            let i = t
                .history()
                .len()
                .checked_sub(y.unsigned_abs() as usize)
                .ok_or(INVALID)?;
            t.history().get(i)
        }
        .ok_or(INVALID)?;
        let c = &row.cells[x as usize];
        let s = c.style;
        let kind = match c.kind {
            CellKind::Blank => 0,
            CellKind::Single => 1,
            CellKind::Wide => 2,
            CellKind::Tail => 3,
            CellKind::Padding => 4,
        };
        Ok(Cell {
            text: c.text.as_bytes().into(),
            fg: color(s.fg),
            bg: color(s.bg),
            underline_color: color(s.underline_color),
            flags: s.flags,
            kind,
            underline: s.underline,
            wrapped: row.wrapped as u8,
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn ratty_v1_text(t: Handle, out: Out<Bytes>) -> i32 {
    bytes(t, out, |h| Ok(h.term.plain_text().into_bytes()))
}
#[unsafe(no_mangle)]
pub extern "C" fn ratty_v1_events(t: Handle, out: Out<Bytes>) -> i32 {
    bytes(t, out, |h| h.term.take_event_bytes().map_err(status))
}
#[unsafe(no_mangle)]
pub extern "C" fn ratty_v1_dirty_rows(t: Handle, out: Out<Bytes>) -> i32 {
    bytes(t, out, |h| {
        Ok(h.term
            .take_dirty_rows()
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect())
    })
}

fn flag(n: u8) -> Result<bool, i32> {
    match n {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(INVALID),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ratty_v1_focus(t: Handle, focused: u8, out: Out<Bytes>) -> i32 {
    call(t, out, |h| Ok(h.term.encode_focus(flag(focused)?).into()))
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ratty_v1_paste_check(
    t: Handle,
    data: *const u8,
    len: usize,
    out: Out<u8>,
) -> i32 {
    call(t, out, |h| {
        Ok(h.term
            .paste_needs_confirmation(unsafe { input(data, len)? }) as u8)
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ratty_v1_paste(
    t: Handle,
    data: *const u8,
    len: usize,
    out: Out<Bytes>,
) -> i32 {
    bytes(t, out, |h| {
        Ok(h.term.encode_paste(unsafe { input(data, len)? }))
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ratty_v1_key(
    t: Handle,
    key: u8,
    action: u8,
    mods: u8,
    consumed: u8,
    composing: u8,
    cp: u32,
    text: *const u8,
    len: usize,
    out: Out<Bytes>,
) -> i32 {
    bytes(t, out, |h| {
        if key >= 176 || mods > 63 || consumed > 63 {
            return Err(INVALID);
        }
        let action = match action {
            0 => KeyAction::Release,
            1 => KeyAction::Press,
            2 => KeyAction::Repeat,
            _ => return Err(INVALID),
        };
        let unshifted = if cp == 0 {
            None
        } else {
            Some(char::from_u32(cp).ok_or(INVALID)?)
        };
        let text = std::str::from_utf8(unsafe { input(text, len)? }).map_err(|_| INVALID)?;
        Ok(h.term.encode_key(KeyEvent {
            key: Key(key),
            action,
            mods,
            consumed,
            composing: flag(composing)?,
            unshifted,
            text,
        }))
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn ratty_v1_mouse(
    t: Handle,
    action: u8,
    button: u8,
    mods: u8,
    held: u8,
    x: i32,
    y: i32,
    out: Out<Bytes>,
) -> i32 {
    bytes(t, out, |h| {
        if button > 11 || mods > 63 {
            return Err(INVALID);
        }
        let action = match action {
            0 => MouseAction::Press,
            1 => MouseAction::Release,
            2 => MouseAction::Motion,
            _ => return Err(INVALID),
        };
        Ok(h.mouse.encode(
            &h.term,
            MouseEvent {
                action,
                button: (button != 0).then_some(button),
                mods,
                x,
                y,
                any_button_pressed: flag(held)?,
            },
        ))
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn ratty_v1_image_limit(t: Handle, limit: usize) -> i32 {
    call(t, Some(&mut MaybeUninit::uninit()), |h| {
        if limit > 64 << 20 {
            return Err(LIMIT);
        }
        h.term.set_image_limit(limit);
        Ok(())
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn ratty_v1_tick(t: Handle, ms: u32, out: Out<u8>) -> i32 {
    call(t, out, |h| Ok(h.term.tick_images(ms) as u8))
}
#[unsafe(no_mangle)]
pub extern "C" fn ratty_v1_paint(t: Handle, w: u32, h: u32, out: Out<Bytes>) -> i32 {
    bytes(t, out, |handle| {
        if w == 0 || h == 0 {
            return Err(INVALID);
        }
        if w > 16384 || h > 16384 || w * h > 16 << 20 {
            return Err(LIMIT);
        }
        let mut layer = vec![0; (w * h * 4) as usize];
        if !handle
            .term
            .paint_images(w, h, &mut layer, i32::MIN..=i32::MAX)
        {
            return Err(INVALID);
        }
        Ok(layer)
    })
}

#[repr(C)]
pub struct Rect {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

#[repr(C)]
pub struct Frame {
    pixels: Bytes,
    damage: *const Rect,
    count: usize,
    stride: u32,
}

/// Reuse a single transparent layer. A size change starts with full damage.
#[unsafe(no_mangle)]
pub extern "C" fn ratty_v1_repaint(
    t: Handle,
    w: u32,
    h: u32,
    min_z: i32,
    max_z: i32,
    out: Out<Frame>,
) -> i32 {
    call(t, out, |host| {
        if w == 0 || h == 0 || min_z > max_z {
            return Err(INVALID);
        }
        if host.surface.as_ref().map(ImageSurface::dimensions) != Some((w, h)) {
            host.surface = Some(ImageSurface::new(w, h).ok_or(LIMIT)?);
        }
        let layer = host.surface.as_mut().unwrap();
        host.damage.clear();
        for area in layer.repaint(&host.term, min_z..=max_z) {
            host.damage.push(Rect {
                x: area.x,
                y: area.y,
                width: area.width,
                height: area.height,
            });
        }
        Ok(Frame {
            pixels: layer.pixels().into(),
            damage: host.damage.as_ptr(),
            count: host.damage.len(),
            stride: w * 4,
        })
    })
}

/// Release the host cache without touching transmitted images or placements.
#[unsafe(no_mangle)]
pub extern "C" fn ratty_v1_drop_surface(t: Handle) -> i32 {
    call(t, Some(&mut MaybeUninit::uninit()), |host| {
        host.surface = None;
        host.damage = Vec::new();
        Ok(())
    })
}
