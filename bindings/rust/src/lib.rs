//! An owned, single-threaded session backed by Ratty ABI 1.
mod display;
mod input;
pub use display::{Cell, Frame, Rect, State};
pub use input::Key;
use std::ffi::c_void;
use std::ptr::{NonNull, null_mut};
use std::slice;

#[repr(C)]
struct Bytes {
    data: *const u8,
    len: usize,
}

impl Bytes {
    unsafe fn copy(&self) -> Vec<u8> {
        if self.len == 0 {
            return Vec::new();
        }
        unsafe { slice::from_raw_parts(self.data, self.len) }.to_vec()
    }
}

pub fn abi_version() -> u32 {
    unsafe { ratty_abi_version() }
}
pub fn reader_version() -> u16 {
    unsafe { ratty_v1_reader_version() }
}

type Handle = *mut c_void;
#[link(name = "ratty")]
unsafe extern "C" {
    fn ratty_abi_version() -> u32;
    fn ratty_v1_reader_version() -> u16;
    fn ratty_v1_new(cols: u16, rows: u16, history: usize, out: *mut Handle) -> i32;
    fn ratty_v1_restore(data: *const u8, len: usize, out: *mut Handle) -> i32;
    fn ratty_v1_free(t: Handle);
    fn ratty_v1_feed(t: Handle, data: *const u8, len: usize, consumed: *mut usize) -> i32;
    fn ratty_v1_resize(t: Handle, cols: u16, rows: u16, w: u32, h: u32) -> i32;
    fn ratty_v1_events(t: Handle, out: *mut Bytes) -> i32;
    fn ratty_v1_text(t: Handle, out: *mut Bytes) -> i32;
    fn ratty_v1_snapshot(t: Handle, version: u16, limit: usize, out: *mut Bytes) -> i32;
}

#[derive(Debug, PartialEq, Eq)]
pub struct Error(pub i32);

fn check(status: i32) -> Result<(), Error> {
    if status == 0 {
        Ok(())
    } else {
        Err(Error(status))
    }
}

pub struct Terminal(NonNull<c_void>);

impl Drop for Terminal {
    fn drop(&mut self) {
        // Only successful constructors produce this unique owning handle.
        unsafe { ratty_v1_free(self.0.as_ptr()) }
    }
}

impl Terminal {
    fn create(init: impl FnOnce(*mut Handle) -> i32) -> Result<Self, Error> {
        if abi_version() != 1 {
            return Err(Error(2));
        }
        let mut ptr = null_mut();
        check(init(&mut ptr))?;
        NonNull::new(ptr).map(Self).ok_or(Error(1))
    }

    pub fn new(cols: u16, rows: u16, history: usize) -> Result<Self, Error> {
        Self::create(|out| unsafe { ratty_v1_new(cols, rows, history, out) })
    }

    pub fn restore(data: &[u8]) -> Result<Self, Error> {
        Self::create(|out| unsafe { ratty_v1_restore(data.as_ptr(), data.len(), out) })
    }

    /// Drain events and retry the remaining suffix after a short feed.
    pub fn feed(&mut self, data: &[u8]) -> Result<usize, Error> {
        let mut consumed = 0;
        check(unsafe { ratty_v1_feed(self.0.as_ptr(), data.as_ptr(), data.len(), &mut consumed) })?;
        Ok(consumed)
    }

    pub fn resize(&mut self, cols: u16, rows: u16, w: u32, h: u32) -> Result<(), Error> {
        check(unsafe { ratty_v1_resize(self.0.as_ptr(), cols, rows, w, h) })
    }

    fn read(&mut self, call: impl FnOnce(Handle, *mut Bytes) -> i32) -> Result<Vec<u8>, Error> {
        let mut out = Bytes {
            data: std::ptr::null(),
            len: 0,
        };
        check(call(self.0.as_ptr(), &mut out))?;
        // The exclusive borrow keeps the ABI slice live through the copy.
        Ok(unsafe { out.copy() })
    }

    pub fn events(&mut self) -> Result<Vec<u8>, Error> {
        self.read(|t, out| unsafe { ratty_v1_events(t, out) })
    }

    pub fn text(&mut self) -> Result<String, Error> {
        let bytes = self.read(|t, out| unsafe { ratty_v1_text(t, out) })?;
        String::from_utf8(bytes).map_err(|_| Error(1))
    }

    pub fn snapshot(&mut self, limit: usize) -> Result<Vec<u8>, Error> {
        self.snapshot_for(reader_version(), limit)
    }
    pub fn snapshot_for(&mut self, reader: u16, limit: usize) -> Result<Vec<u8>, Error> {
        self.read(|t, out| unsafe { ratty_v1_snapshot(t, reader, limit, out) })
    }
}

#[test]
fn resume() -> Result<(), Error> {
    assert!(Terminal::new(0, 1, 0).is_err());
    assert!(Terminal::restore(&[]).is_err());
    let mut t = Terminal::new(8, 2, 0)?;
    assert_eq!(t.feed(b"ab\x1b[6n\xe7")?, 7);
    assert_eq!(t.snapshot(1), Err(Error(3)));
    let state = t.snapshot(65536)?;
    drop(t);
    let mut t = Terminal::restore(&state)?;
    t.feed(b"\x95\x8c")?;
    assert_eq!(t.text()?, "ab界\n");
    assert_eq!(t.events()?, b"\x06\x06\0\0\0\x1b[1;3R");
    t.resize(12, 3, 8, 16)?;
    assert_eq!(t.text()?, "ab界\n\n");
    assert_eq!(t.feed(&[7; 300])?, 256);
    assert_eq!(t.events()?, vec![0; 256]);
    Ok(())
}

#[test]
fn full_abi() -> Result<(), Error> {
    let mut t = Terminal::new(8, 2, 2)?;
    assert_eq!(t.dirty_rows()?, [0, 1]);
    t.feed("A\r\n\x1b[31m界\r\nB".as_bytes())?;
    assert_eq!(t.state()?.history, 1);
    assert_eq!(t.cell(0, -1)?.text, "A");
    let cell = t.cell(0, 0)?;
    assert_eq!((cell.text.as_str(), cell.kind, cell.fg), ("界", 2, 1));
    assert_eq!(t.cell(1, 0)?.kind, 3);
    assert!(t.cell(10, 0).is_err());
    t.resize(10, 4, 8, 16)?;
    t.feed(b"\x1b[?1;1004;1000;1006;2004h")?;
    assert_eq!(t.focus(true)?, b"\x1b[I");
    assert!(t.paste_check(b"\x1b[201~")?);
    assert_eq!(t.paste(b"a\nb")?, b"\x1b[200~a\nb\x1b[201~");
    assert_eq!(
        t.key(Key {
            key: 78,
            action: 1,
            ..Key::default()
        })?,
        b"\x1bOA"
    );
    assert_eq!(t.mouse(0, 1, 0, true, 8, 16)?, b"\x1b[<0;2;2M");
    t.image_limit(4096)?;
    t.feed(b"\x1b[H\x1b_Ga=T,i=7,f=24,s=1,v=1,c=1,r=1,C=1;/wAA\x1b\\")?;
    assert!(!t.tick(10)?);
    let f = t.repaint(80, 64, -1, 1)?;
    assert_eq!(f.pixels, t.paint(80, 64)?);
    assert!(t.repaint(80, 64, -1, 1)?.damage.is_empty());
    t.drop_surface()?;
    assert_eq!(t.repaint(80, 64, -1, 1)?.damage[0].width, 80);
    assert_eq!(&f.pixels[..4], &[255, 0, 0, 255]);
    Ok(())
}
