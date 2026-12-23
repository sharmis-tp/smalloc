//! A small memory allocator for Solana programs.
//!
//! Solana's default allocator never frees. Smalloc does, in a few hundred
//! bytes of bookkeeping.
//!
//! # Usage
//!
//! Add a `custom-heap` feature to your program's `Cargo.toml`, which stops the
//! SDK from installing its own allocator:
//!
//! ```toml
//! [features]
//! default = ["custom-heap"]
//! custom-heap = []
//! ```
//!
//! Then, next to your entrypoint:
//!
//! ```
//! use smalloc::Smalloc;
//!
//! const HEAP_START: usize = 0x3_0000_0000;
//! const HEAP_LENGTH: usize = 32 * 1024;
//!
//! // Start, length, smallest block, page size.
//! #[cfg(target_os = "solana")]
//! #[global_allocator]
//! static ALLOC: Smalloc<HEAP_START, HEAP_LENGTH, 16, 1024> = Smalloc::new();
//! ```
//!
//! # Requirements
//!
//! `START..START + LENGTH` must be readable, writable, zeroed before first use
//! and used by nothing else. The Solana runtime guarantees this for the heap.
//!
//! **Single-threaded only.** There is no locking, because Solana programs have
//! no threads. Do not install it as the global allocator anywhere else.

#![no_std]

mod heap;
#[cfg(test)]
mod tests;

pub use heap::{Heap, Stats};

use core::alloc::{GlobalAlloc, Layout};

/// An allocator over the fixed region `START..START + LENGTH`.
///
/// `MIN` is the smallest block handed out and `PAGE_SIZE` the unit in which
/// memory is assigned to a block size. Both must be powers of two and `START`
/// a multiple of `PAGE_SIZE`; bad parameters fail to compile when used in a
/// `static`. See the [crate documentation](crate) for the requirements on the
/// region itself.
#[derive(Debug, Default)]
pub struct Smalloc<
    const START: usize,
    const LENGTH: usize,
    const MIN: usize,
    const PAGE_SIZE: usize,
>;

impl<const START: usize, const LENGTH: usize, const MIN: usize, const PAGE_SIZE: usize>
    Smalloc<START, LENGTH, MIN, PAGE_SIZE>
{
    /// Creates the allocator. Memory is not touched until the first allocation.
    pub const fn new() -> Self {
        assert!(START > 0, "START must not be null");
        assert!(
            START % PAGE_SIZE == 0,
            "START must be a multiple of PAGE_SIZE"
        );
        assert!(START.checked_add(LENGTH).is_some(), "region wraps around");
        Heap::<LENGTH, MIN, PAGE_SIZE>::check_parameters();
        Smalloc
    }

    const fn heap(&self) -> Heap<LENGTH, MIN, PAGE_SIZE> {
        // SAFETY: `new` checked alignment; the crate-level requirements make
        // the region valid, zeroed and exclusively ours.
        unsafe { Heap::new(START as *mut u8) }
    }
}

// SAFETY: `Heap` returns null or a block that satisfies the layout and
// overlaps no other live block, and it never unwinds. Its preconditions are
// the same as those of `GlobalAlloc`.
unsafe impl<const START: usize, const LENGTH: usize, const MIN: usize, const PAGE_SIZE: usize>
    GlobalAlloc for Smalloc<START, LENGTH, MIN, PAGE_SIZE>
{
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: forwarded from the caller.
        unsafe { self.heap().alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: forwarded from the caller.
        unsafe { self.heap().dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: forwarded from the caller.
        unsafe { self.heap().realloc(ptr, layout, new_size) }
    }
}
