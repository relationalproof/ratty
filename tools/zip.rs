//! Host zlib adapter for the shared-source rustc builds. Native builds use Rattle zip.
#[link(name = "z")]
unsafe extern "C" {
    fn uncompress2(out: *mut u8, size: *mut usize, input: *const u8, len: *mut usize) -> i32;
}

pub fn decompress(input: &[u8], out: &mut [u8]) -> Result<usize, ()> {
    let mut size = out.len();
    let mut len = input.len();
    // Both slice buffers remain live for the call and carry their exact lengths.
    let status = unsafe { uncompress2(out.as_mut_ptr(), &mut size, input.as_ptr(), &mut len) };
    if status == 0 && len == input.len() { Ok(size) } else { Err(()) }
}
