//! The allocator proper.
//!
//! ```text
//! | init:u16 | list_head:u16 per class | Page per page | blocks and pages ... |
//! ```
//!
//! Each page is free, holds bookkeeping, belongs to a large allocation, or is
//! split into equal blocks of one power-of-two class. Every split page has its
//! own free list and use count, so it can be returned the moment it empties.
//! Pages with a spare block are linked into their class's list.
//!
//! Page and block references are stored as `index + 1`, so zeroed memory reads
//! as "none".

use core::{alloc::Layout, mem::size_of, ptr};

const FREE: u16 = 0;
const META: u16 = 1;
const LARGE: u16 = 2;
/// `SMALL + class` marks a page split into blocks.
const SMALL: u16 = 3;

/// Bookkeeping for one page. All zero means free.
#[repr(C)]
struct Page {
    kind: u16,
    /// Live blocks. The page is released when this reaches zero.
    used: u16,
    /// Blocks handed out at least once; later ones are untouched memory.
    carved: u16,
    /// First freed block, linked through the blocks themselves.
    free: u16,
    prev: u16,
    next: u16,
}

/// How a request is satisfied.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fit {
    Small(usize),
    Pages(usize),
}

/// The allocator over a region whose address is known only at run time.
///
/// [`Smalloc`](crate::Smalloc) is the same thing at a fixed address. Use this
/// one for tests on the host. It holds nothing but the address: all state is
/// in the region.
#[derive(Debug)]
pub struct Heap<const LENGTH: usize, const MIN: usize, const PAGE_SIZE: usize> {
    base: *mut u8,
}

/// How a heap's pages are being used.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Stats {
    /// Pages available for anything.
    pub free_pages: usize,
    /// Longest run of adjacent free pages, which bounds the next large allocation.
    pub largest_free_run: usize,
    /// Pages split into small blocks.
    pub small_pages: usize,
    /// Pages in large allocations.
    pub large_pages: usize,
}

impl<const LENGTH: usize, const MIN: usize, const PAGE_SIZE: usize> Heap<LENGTH, MIN, PAGE_SIZE> {
    const PAGES: usize = LENGTH / PAGE_SIZE;
    /// Block sizes `MIN`, `2 * MIN`, ... up to half a page.
    pub(crate) const CLASSES: usize = (PAGE_SIZE.ilog2() - MIN.ilog2()) as usize;
    const PAGES_AT: usize = size_of::<u16>() * (1 + Self::CLASSES);
    pub(crate) const META_BYTES: usize = Self::PAGES_AT + Self::PAGES * size_of::<Page>();

    pub(crate) const fn check_parameters() {
        assert!(MIN.is_power_of_two(), "MIN must be a power of two");
        assert!(
            PAGE_SIZE.is_power_of_two(),
            "PAGE_SIZE must be a power of two"
        );
        assert!(MIN >= size_of::<usize>(), "MIN is too small");
        assert!(MIN <= PAGE_SIZE, "MIN must not exceed PAGE_SIZE");
        assert!(
            LENGTH % PAGE_SIZE == 0,
            "LENGTH must be a multiple of PAGE_SIZE"
        );
        assert!(Self::PAGES < u16::MAX as usize, "too many pages");
        assert!(
            PAGE_SIZE / MIN < u16::MAX as usize,
            "too many blocks per page"
        );
        assert!(
            Self::META_BYTES + PAGE_SIZE <= LENGTH,
            "LENGTH leaves no room after bookkeeping"
        );
    }

    /// Manages `LENGTH` bytes at `base`.
    ///
    /// Several `Heap`s with the same address and parameters share one state.
    ///
    /// # Panics
    /// If the parameters are invalid; see [`Smalloc`](crate::Smalloc).
    ///
    /// # Safety
    /// * `base` is a multiple of `PAGE_SIZE`.
    /// * `base..base + LENGTH` is valid for reads and writes for as long as
    ///   the heap or anything allocated from it is in use, and nothing else
    ///   accesses it.
    /// * The region is zeroed, or was last used by an identical `Heap`.
    pub const unsafe fn new(base: *mut u8) -> Self {
        Self::check_parameters();
        Self { base }
    }

    // ---- bookkeeping ----------------------------------------------------

    /// Head of the list of pages with room, for `class`.
    fn head(&self, class: usize) -> *mut u16 {
        debug_assert!(class < Self::CLASSES);
        // SAFETY: within the bookkeeping area, which is within the region.
        unsafe { self.base.cast::<u16>().add(1 + class) }
    }

    fn page(&self, i: usize) -> *mut Page {
        debug_assert!(i < Self::PAGES);
        // SAFETY: as above. `PAGES_AT` is even and `base` page-aligned, so the
        // result is aligned for `Page`, whose alignment is 2.
        unsafe { self.base.add(Self::PAGES_AT).cast::<Page>().add(i) }
    }

    fn kind(&self, i: usize) -> u16 {
        // SAFETY: `page` returns a valid pointer and all bit patterns are valid.
        unsafe { (*self.page(i)).kind }
    }

    fn block(&self, page: usize, class: usize, i: usize) -> *mut u8 {
        debug_assert!(i < Self::blocks(class));
        // SAFETY: block `i` lies inside `page`, which lies inside the region.
        unsafe { self.base.add(page * PAGE_SIZE + i * (MIN << class)) }
    }

    const fn blocks(class: usize) -> usize {
        PAGE_SIZE / (MIN << class)
    }

    /// Byte offset of an allocated block. Requires `ptr` to be ours.
    fn offset(&self, ptr: *mut u8) -> usize {
        let offset = (ptr as usize).wrapping_sub(self.base as usize);
        debug_assert!(offset < LENGTH, "pointer is not from this heap");
        offset
    }

    fn init(&self) {
        // SAFETY: `base` is valid and aligned.
        unsafe {
            if *self.base.cast::<u16>() != 0 {
                return;
            }
            *self.base.cast::<u16>() = 1;
        }
        let whole = Self::META_BYTES / PAGE_SIZE;
        let rest = Self::META_BYTES % PAGE_SIZE;
        for i in 0..whole {
            // SAFETY: `check_parameters` ensures bookkeeping fits the region.
            unsafe { (*self.page(i)).kind = META };
        }
        if rest == 0 {
            return;
        }
        let taken = rest.div_ceil(MIN);
        if Self::CLASSES == 0 || taken >= Self::blocks(0) {
            // SAFETY: as above.
            unsafe { (*self.page(whole)).kind = META };
            return;
        }
        // Use the tail of the last bookkeeping page for the smallest blocks.
        // Counting the bookkeeping as one live block keeps it from being freed.
        // SAFETY: as above.
        unsafe {
            let p = self.page(whole);
            (*p).kind = SMALL;
            (*p).used = 1;
            (*p).carved = taken as u16;
        }
        self.link(whole, 0);
    }

    fn link(&self, page: usize, class: usize) {
        let head = self.head(class);
        // SAFETY: `head`, `page` and every non-zero list entry are valid.
        unsafe {
            let old = *head;
            (*self.page(page)).prev = 0;
            (*self.page(page)).next = old;
            if old != 0 {
                (*self.page(old as usize - 1)).prev = page as u16 + 1;
            }
            *head = page as u16 + 1;
        }
    }

    fn unlink(&self, page: usize, class: usize) {
        // SAFETY: as in `link`; `page` is on `class`'s list.
        unsafe {
            let (prev, next) = ((*self.page(page)).prev, (*self.page(page)).next);
            if prev == 0 {
                *self.head(class) = next;
            } else {
                (*self.page(prev as usize - 1)).next = next;
            }
            if next != 0 {
                (*self.page(next as usize - 1)).prev = prev;
            }
        }
    }

    /// Decides how to serve a request. Sizes stay `usize` throughout, so a
    /// request that is too large asks for more pages than exist and fails.
    ///
    /// A block of size `s` starts at a multiple of `s`, so rounding the size
    /// up to the alignment is enough to align small blocks.
    fn fit(size: usize, align: usize) -> Fit {
        let need = size.max(align).max(MIN);
        if need <= PAGE_SIZE / 2 {
            let class = need.next_power_of_two().ilog2() - MIN.ilog2();
            Fit::Small(class as usize)
        } else {
            Fit::Pages(size.max(1).div_ceil(PAGE_SIZE))
        }
    }

    // ---- allocation -----------------------------------------------------

    /// Allocates a block, or returns null if there is no room.
    ///
    /// # Safety
    /// The region is as described in [`Heap::new`]. Memory is uninitialised.
    pub unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        self.init();
        match Self::fit(layout.size(), layout.align()) {
            Fit::Small(class) => self.alloc_small(class),
            Fit::Pages(n) => self.alloc_pages(n, layout.align()),
        }
    }

    fn alloc_small(&self, class: usize) -> *mut u8 {
        // SAFETY: `head` is valid.
        let head = unsafe { *self.head(class) };
        let page = if head != 0 {
            head as usize - 1
        } else {
            // Small pages fill from the bottom and large runs from the top,
            // which keeps the free middle in one piece.
            let Some(i) = (0..Self::PAGES).find(|i| self.kind(*i) == FREE) else {
                return ptr::null_mut();
            };
            // SAFETY: `i` is a valid page that nobody is using.
            unsafe {
                *self.page(i) = Page {
                    kind: SMALL + class as u16,
                    used: 0,
                    carved: 0,
                    free: 0,
                    prev: 0,
                    next: 0,
                };
            }
            self.link(i, class);
            i
        };
        // SAFETY: `page` is split into `class` blocks and has room, because it
        // is on the list. A freed block holds the link that `dealloc_small`
        // wrote, and nobody else may touch it.
        unsafe {
            let p = self.page(page);
            let block = if (*p).free != 0 {
                let b = self.block(page, class, (*p).free as usize - 1);
                (*p).free = *b.cast::<u16>();
                b
            } else {
                (*p).carved += 1;
                self.block(page, class, (*p).carved as usize - 1)
            };
            (*p).used += 1;
            if self.is_full(page, class) {
                self.unlink(page, class);
            }
            block
        }
    }

    fn is_full(&self, page: usize, class: usize) -> bool {
        let p = self.page(page);
        // SAFETY: `page` returns a valid pointer.
        unsafe { (*p).free == 0 && (*p).carved as usize == Self::blocks(class) }
    }

    fn alloc_pages(&self, n: usize, align: usize) -> *mut u8 {
        let mut run = 0;
        for i in (0..Self::PAGES).rev() {
            run = if self.kind(i) == FREE { run + 1 } else { 0 };
            // SAFETY: page `i` is inside the region.
            let start = unsafe { self.base.add(i * PAGE_SIZE) };
            if run >= n && start as usize & (align - 1) == 0 {
                self.set_kind(i, n, LARGE);
                return start;
            }
        }
        ptr::null_mut()
    }

    fn set_kind(&self, first: usize, n: usize, kind: u16) {
        for i in first..first + n {
            // SAFETY: `page` returns a valid pointer.
            unsafe { (*self.page(i)).kind = kind };
        }
    }

    /// Frees a block.
    ///
    /// # Safety
    /// `ptr` came from this heap with this `layout` and has not been freed.
    pub unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        let offset = self.offset(ptr);
        let page = offset / PAGE_SIZE;
        match Self::fit(layout.size(), layout.align()) {
            Fit::Small(class) => {
                debug_assert_eq!(self.kind(page), SMALL + class as u16);
                self.free_small(page, class, offset % PAGE_SIZE / (MIN << class));
            }
            Fit::Pages(n) => {
                debug_assert_eq!(self.kind(page), LARGE);
                self.set_kind(page, n, FREE);
            }
        }
    }

    fn free_small(&self, page: usize, class: usize, i: usize) {
        let was_full = self.is_full(page, class);
        // SAFETY: block `i` was live and is now ours, and is large enough and
        // aligned for a `u16` because `MIN >= size_of::<usize>()`.
        let used = unsafe {
            let p = self.page(page);
            *self.block(page, class, i).cast::<u16>() = (*p).free;
            (*p).free = i as u16 + 1;
            (*p).used -= 1;
            (*p).used
        };
        if used == 0 {
            // It had room before this call, so it is on the list: a page holds
            // at least two blocks, and only this one was live.
            self.unlink(page, class);
            self.set_kind(page, 1, FREE);
        } else if was_full {
            self.link(page, class);
        }
    }

    /// Resizes a block, in place where possible. On failure returns null and
    /// leaves the original untouched.
    ///
    /// # Safety
    /// As for [`Heap::dealloc`]; `new_size` rounded up to the alignment does
    /// not overflow `isize`. On success the old pointer is dead.
    pub unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let old = Self::fit(layout.size(), layout.align());
        let new = Self::fit(new_size, layout.align());
        if old == new {
            return ptr;
        }
        if let (Fit::Pages(old), Fit::Pages(new)) = (old, new) {
            let first = self.offset(ptr) / PAGE_SIZE;
            if new < old {
                self.set_kind(first + new, old - new, FREE);
                return ptr;
            }
            let end = first + new;
            if end <= Self::PAGES && (first + old..end).all(|i| self.kind(i) == FREE) {
                self.set_kind(first + old, new - old, LARGE);
                return ptr;
            }
        }
        // SAFETY: the alignment is valid and the caller vouches for the size.
        let new_layout = unsafe { Layout::from_size_align_unchecked(new_size, layout.align()) };
        // SAFETY: old and new blocks are distinct live blocks at least as
        // large as their layouts; the old one is freed only after the copy.
        unsafe {
            let to = self.alloc(new_layout);
            if !to.is_null() {
                ptr::copy_nonoverlapping(ptr, to, layout.size().min(new_size));
                self.dealloc(ptr, layout);
            }
            to
        }
    }

    /// Counts pages by use. Takes time proportional to the number of pages.
    pub fn stats(&self) -> Stats {
        self.init();
        let mut s = Stats::default();
        let mut run = 0;
        for i in 0..Self::PAGES {
            let kind = self.kind(i);
            run = if kind == FREE { run + 1 } else { 0 };
            s.largest_free_run = s.largest_free_run.max(run);
            match kind {
                FREE => s.free_pages += 1,
                META => {}
                LARGE => s.large_pages += 1,
                _ => s.small_pages += 1,
            }
        }
        s
    }

    /// Panics unless the bookkeeping is consistent.
    #[cfg(test)]
    pub(crate) fn check(&self) {
        self.init();
        let mut listed = 0;
        for class in 0..Self::CLASSES {
            // SAFETY: all pointers come from the accessors above.
            unsafe {
                let (mut prev, mut at) = (0, *self.head(class));
                while at != 0 {
                    let p = self.page(at as usize - 1);
                    assert_eq!((*p).kind, SMALL + class as u16);
                    assert_eq!((*p).prev, prev);
                    assert!(!self.is_full(at as usize - 1, class));
                    (prev, at) = (at, (*p).next);
                    listed += 1;
                    assert!(listed <= Self::PAGES, "list has a cycle");
                }
            }
        }
        let mut with_room = 0;
        for i in (0..Self::PAGES).filter(|i| self.kind(*i) >= SMALL) {
            let class = (self.kind(i) - SMALL) as usize;
            // SAFETY: as above.
            unsafe {
                let p = self.page(i);
                let (mut free, mut at) = (0, (*p).free);
                while at != 0 {
                    assert!(at <= (*p).carved, "free block was never carved");
                    at = *self.block(i, class, at as usize - 1).cast::<u16>();
                    free += 1;
                    assert!(free <= (*p).carved, "free list has a cycle");
                }
                assert!((*p).used > 0, "empty page was not released");
                let hidden = if i == Self::META_BYTES / PAGE_SIZE {
                    (Self::META_BYTES % PAGE_SIZE).div_ceil(MIN) as u16 - 1
                } else {
                    0
                };
                assert_eq!((*p).used + free + hidden, (*p).carved);
            }
            with_room += usize::from(!self.is_full(i, class));
        }
        assert_eq!(listed, with_room);
    }
}
