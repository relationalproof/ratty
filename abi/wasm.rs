//! Scratch memory for the JavaScript bridge. Match every allocation with its original size.
use std::alloc::{Layout, alloc, dealloc};

#[unsafe(no_mangle)]
pub extern "C" fn ratty_alloc(size: usize) -> *mut u8 {
    match Layout::from_size_align(size, 8) {
        Ok(layout) if size > 0 => unsafe { alloc(layout) },
        _ => std::ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ratty_dealloc(ptr: *mut u8, size: usize) {
    unsafe { dealloc(ptr, Layout::from_size_align(size, 8).unwrap()) };
}
