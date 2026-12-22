//! An owned, single-threaded session backed by Ratty ABI 1.
use std::ffi::c_void;
use std::ptr::{NonNull, null_mut};
use std::slice;

#[repr(C)]
struct Bytes {
    data: *const u8,
    len: usize,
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
        if unsafe { ratty_abi_version() } != 1 {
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
        if out.len == 0 {
            return Ok(Vec::new());
        }
        // The exclusive borrow keeps the ABI slice live through the copy.
        Ok(unsafe { slice::from_raw_parts(out.data, out.len) }.to_vec())
    }

    pub fn events(&mut self) -> Result<Vec<u8>, Error> {
        self.read(|t, out| unsafe { ratty_v1_events(t, out) })
    }

    pub fn text(&mut self) -> Result<String, Error> {
        let bytes = self.read(|t, out| unsafe { ratty_v1_text(t, out) })?;
        String::from_utf8(bytes).map_err(|_| Error(1))
    }

    pub fn snapshot(&mut self, limit: usize) -> Result<Vec<u8>, Error> {
        self.read(|t, out| unsafe { ratty_v1_snapshot(t, ratty_v1_reader_version(), limit, out) })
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
