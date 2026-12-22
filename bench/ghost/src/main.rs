//! Own the C probe and share the exact timers and framing with Ratty.
#[path = "../../src/driver.rs"]
mod driver;
use std::ffi::c_void;

unsafe extern "C" {
    fn probe_new(cols: u16, rows: u16, history: usize) -> *mut c_void;
    fn probe_input(p: *mut c_void, data: *const u8, len: usize, out: *mut c_void);
    fn probe_free(p: *mut c_void);
    fn probe_write(p: *mut c_void, data: *const u8, len: usize, out: *mut c_void);
    fn probe_resize(p: *mut c_void, dims: *const u16, out: *mut c_void);
    fn probe_dump(p: *mut c_void, out: *mut c_void);
}

// C calls this synchronously with the borrowed output vector. The byte
// slices belong to the C adapter and are copied before the callback returns.
#[unsafe(no_mangle)]
unsafe extern "C" fn append_bytes(out: *mut c_void, data: *const u8, len: usize) {
    if len != 0 {
        unsafe {
            (*out.cast::<Vec<u8>>()).extend_from_slice(std::slice::from_raw_parts(data, len));
        }
    }
}

struct Engine(*mut c_void);

impl Drop for Engine {
    fn drop(&mut self) {
        unsafe { probe_free(self.0) }
    }
}

impl Engine {
    fn new(history: usize) -> Self {
        Self(unsafe { probe_new(driver::COLS, driver::ROWS, history) })
    }

    fn resize(&mut self, dims: [u16; 4], trace: &mut Vec<u8>) {
        unsafe { probe_resize(self.0, dims.as_ptr(), std::ptr::from_mut(trace).cast()) }
    }

    fn feed(&mut self, bytes: &[u8], trace: &mut Vec<u8>) {
        unsafe {
            probe_write(
                self.0,
                bytes.as_ptr(),
                bytes.len(),
                std::ptr::from_mut(trace).cast(),
            )
        }
    }

    fn input(&mut self, data: &[u8], out: &mut Vec<u8>) {
        unsafe {
            probe_input(
                self.0,
                data.as_ptr(),
                data.len(),
                std::ptr::from_mut(out).cast(),
            )
        }
    }

    fn dump(&mut self, out: &mut Vec<u8>) {
        unsafe { probe_dump(self.0, std::ptr::from_mut(out).cast()) }
    }
}

fn main() {
    driver::run();
}
