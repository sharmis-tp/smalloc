//! What Smalloc is compared with.

/// Smalloc 0.1.2, unchanged except that a leftover `dbg!` call is removed.
#[allow(
    warnings,
    unsafe_op_in_unsafe_fn,
    clippy::all,
    clippy::undocumented_unsafe_blocks
)]
#[rustfmt::skip]
pub mod legacy;

use std::{
    alloc::{GlobalAlloc, Layout},
    ptr::null_mut,
};

/// Solana's default: hands out addresses downwards and never frees.
pub struct Bump {
    pub start: usize,
    pub length: usize,
}

// SAFETY: single-threaded use over an exclusive region, as in the Solana SDK.
unsafe impl GlobalAlloc for Bump {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pos = self.start as *mut usize;
        // SAFETY: the region starts with the current position.
        unsafe {
            let top = if *pos == 0 {
                self.start + self.length
            } else {
                *pos
            };
            let at = top.saturating_sub(layout.size()) & !(layout.align() - 1);
            if at < self.start + size_of::<usize>() {
                return null_mut();
            }
            *pos = at;
            at as *mut u8
        }
    }
    unsafe fn dealloc(&self, _: *mut u8, _: Layout) {}
}
