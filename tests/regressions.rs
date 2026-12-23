//! One test per bug fixed in 0.2.0, plus the allocator at a fixed address.
#![allow(missing_docs, clippy::undocumented_unsafe_blocks)]

use smalloc::Heap;
use std::alloc::{alloc_zeroed, dealloc, Layout};

const KIB: usize = 1024;
const LENGTH: usize = 32 * KIB;
type SolanaHeap = Heap<LENGTH, 16, KIB>;

fn with_heap(f: impl FnOnce(&SolanaHeap, usize)) {
    let region = layout(LENGTH, 4096);
    unsafe {
        let base = alloc_zeroed(region);
        f(&SolanaHeap::new(base), base as usize);
        dealloc(base, region);
    }
}

fn layout(size: usize, align: usize) -> Layout {
    Layout::from_size_align(size, align).unwrap()
}

/// Allocates until the heap refuses.
fn fill(heap: &SolanaHeap, l: Layout) -> Vec<*mut u8> {
    let next = || Some(unsafe { heap.alloc(l) }).filter(|p| !p.is_null());
    std::iter::from_fn(next).collect()
}

/// Sizes were truncated to 32 bits, so 3 GiB got a 16-byte block.
#[test]
#[cfg(target_pointer_width = "64")]
fn sizes_beyond_32_bits_are_refused() {
    with_heap(|h, _| unsafe {
        for size in [3 << 30, (4 << 30) + 16, isize::MAX as usize - 7] {
            assert!(h.alloc(layout(size, 8)).is_null(), "{size}");
        }
        let p = h.alloc(layout(16, 8));
        assert!(h.realloc(p, layout(16, 8), 3 << 30).is_null());
    });
}

/// `page_count - n` wrapped, giving an address before the heap.
#[test]
fn requests_larger_than_the_heap_are_refused() {
    with_heap(|h, _| unsafe {
        for size in [LENGTH - 100, LENGTH, LENGTH + 1, 33 * KIB, 1 << 20] {
            assert!(h.alloc(layout(size, 8)).is_null(), "{size}");
        }
        assert!(!h.alloc(layout(31 * KIB, 8)).is_null());
    });
}

/// Alignment was ignored.
#[test]
fn alignment_is_honoured() {
    with_heap(|h, _| unsafe {
        for align in [1, 8, 32, 64, 256, 512, 1024, 2048, 4096] {
            for size in [1, 16, 100, 1500] {
                h.alloc(layout(16, 8));
                let p = h.alloc(layout(size, align));
                assert!(!p.is_null() && p as usize % align == 0, "{size}/{align}");
                h.dealloc(p, layout(size, align));
            }
        }
    });
}

/// Pages stayed with the first block size that used them.
#[test]
fn freed_small_blocks_can_become_anything() {
    with_heap(|h, _| unsafe {
        let small = layout(16, 8);
        let blocks = fill(h, small);
        assert!(blocks.len() > 2000, "{}", blocks.len());
        assert!(h.alloc(layout(32, 8)).is_null());
        blocks.into_iter().for_each(|p| h.dealloc(p, small));
        assert!(!h.alloc(layout(31 * KIB, 8)).is_null());
    });
}

/// Set-up scribbled over the page table, losing pages.
#[test]
fn every_page_is_usable_from_the_start() {
    with_heap(|h, base| {
        let mut pages = fill(h, layout(KIB, 8));
        pages.sort();
        let want: Vec<_> = (1..32).map(|i| base + i * KIB).collect();
        assert_eq!(pages.iter().map(|p| *p as usize).collect::<Vec<_>>(), want);
    });
}

/// Growing in place matters: a moving `Vec` needs both copies at once.
#[test]
fn large_blocks_resize_in_place_when_they_can() {
    with_heap(|h, _| unsafe {
        let p = h.alloc(layout(20 * KIB, 8));
        assert_eq!(h.realloc(p, layout(20 * KIB, 8), 4 * KIB), p);
        assert_eq!(h.realloc(p, layout(4 * KIB, 8), 20 * KIB), p);
        assert!(h.realloc(p, layout(20 * KIB, 8), 31 * KIB).is_null());
        h.dealloc(p, layout(20 * KIB, 8));
        assert_eq!(h.stats().free_pages, 31);
    });
}

/// The real type, at the real Solana address.
#[test]
#[cfg(all(target_os = "linux", target_pointer_width = "64", not(miri)))]
fn works_at_the_solana_heap_address() {
    use smalloc::Smalloc;
    use std::alloc::GlobalAlloc;
    extern "C" {
        fn mmap(addr: usize, len: usize, prot: i32, flags: i32, fd: i32, off: i64) -> usize;
    }
    const START: usize = 0x3_0000_0000;
    static ALLOC: Smalloc<START, LENGTH, 16, KIB> = Smalloc::new();
    unsafe {
        // READ|WRITE, PRIVATE|ANONYMOUS|FIXED_NOREPLACE.
        assert_eq!(mmap(START, LENGTH, 3, 0x10_0022, -1, 0), START);
        let l = layout(100, 8);
        let p = ALLOC.alloc(l);
        p.write_bytes(7, 100);
        let q = ALLOC.realloc(p, l, 5000);
        assert!((0..100).all(|i| *q.add(i) == 7));
        assert!((START..START + LENGTH).contains(&(q as usize)));
        ALLOC.dealloc(q, layout(5000, 8));
        let z = ALLOC.alloc_zeroed(l);
        assert!((0..100).all(|i| *z.add(i) == 0));
    }
}
