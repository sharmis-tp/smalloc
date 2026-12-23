//! Property tests with access to the allocator's internals. Run under Miri in CI.
extern crate std;

use crate::Heap;
use core::alloc::Layout;
use proptest::prelude::*;
use std::{alloc, vec::Vec};

struct Region(*mut u8, Layout);

impl Region {
    fn new(length: usize, align: usize) -> Self {
        let l = Layout::from_size_align(length, align).unwrap();
        // SAFETY: `length` is not zero.
        Self(unsafe { alloc::alloc_zeroed(l) }, l)
    }
}

impl Drop for Region {
    fn drop(&mut self) {
        // SAFETY: allocated in `new` with the same layout.
        unsafe { alloc::dealloc(self.0, self.1) }
    }
}

#[derive(Debug, Clone)]
enum Op {
    Alloc(usize, u32),
    Free(prop::sample::Index),
    Realloc(prop::sample::Index, usize),
}

fn size() -> impl Strategy<Value = usize> {
    prop_oneof![6 => 1usize..200, 3 => 200usize..3000, 1 => 3000usize..40_000, 1 => (isize::MAX as usize - 9000)..(isize::MAX as usize - 8200)]
}

fn op() -> impl Strategy<Value = Op> {
    let align = prop_oneof![4 => 0u32..5, 1 => 5u32..14];
    prop_oneof![
        5 => (size(), align).prop_map(|(s, a)| Op::Alloc(s, a)),
        3 => any::<prop::sample::Index>().prop_map(Op::Free),
        2 => (any::<prop::sample::Index>(), size()).prop_map(|(i, s)| Op::Realloc(i, s)),
    ]
}

struct Live {
    ptr: *mut u8,
    layout: Layout,
    tag: u8,
}

impl Live {
    fn fill(&self) {
        // SAFETY: the block is live and this long.
        unsafe { self.ptr.write_bytes(self.tag, self.layout.size()) };
    }
    /// Any overlap with another block shows up as a foreign tag.
    fn assert_intact(&self, len: usize) {
        // SAFETY: as above, and `fill` initialised it.
        let bytes = unsafe { core::slice::from_raw_parts(self.ptr, len) };
        // Miri is slow, and it checks accesses itself, so sample there.
        let mut sample = bytes.iter().step_by(if cfg!(miri) { 61 } else { 1 });
        assert!(sample.all(|b| *b == self.tag), "contents changed");
    }
}

fn exercise<const L: usize, const M: usize, const P: usize>(ops: &[Op]) {
    let region = Region::new(L, 8192);
    // SAFETY: zeroed, aligned, exclusive, and outlives the heap.
    let heap = unsafe { Heap::<L, M, P>::new(region.0) };
    let fresh = heap.stats();
    let mut live: Vec<Live> = Vec::new();
    let in_bounds = |b: &Live| {
        let at = b.ptr as usize - region.0 as usize;
        assert!(at >= Heap::<L, M, P>::META_BYTES && at + b.layout.size() <= L);
        assert_eq!(b.ptr as usize % b.layout.align(), 0, "misaligned");
    };
    for (n, op) in ops.iter().enumerate() {
        let tag = n as u8 | 1;
        match op {
            Op::Alloc(size, align) => {
                let Ok(layout) = Layout::from_size_align(*size, 1 << align) else {
                    continue;
                };
                let before = heap.stats();
                // SAFETY: the region is valid.
                let ptr = unsafe { heap.alloc(layout) };
                if ptr.is_null() {
                    // Refusing is only allowed when there really is no run.
                    let pages = size.div_ceil(P);
                    let ok = before.largest_free_run < pages.max(1) || 1 << align > P;
                    assert!(ok, "refused {layout:?} with {before:?}");
                } else {
                    let b = Live { ptr, layout, tag };
                    in_bounds(&b);
                    b.fill();
                    live.push(b);
                }
            }
            Op::Free(i) if !live.is_empty() => {
                let b = live.swap_remove(i.index(live.len()));
                b.assert_intact(b.layout.size());
                // SAFETY: live, and removed from the model.
                unsafe { heap.dealloc(b.ptr, b.layout) };
            }
            Op::Realloc(i, size) if !live.is_empty() => {
                let i = i.index(live.len());
                let b = &mut live[i];
                let Ok(layout) = Layout::from_size_align(*size, b.layout.align()) else {
                    continue;
                };
                // SAFETY: live; the new layout was validated.
                let ptr = unsafe { heap.realloc(b.ptr, b.layout, *size) };
                if ptr.is_null() {
                    b.assert_intact(b.layout.size());
                } else {
                    let kept = b.layout.size().min(*size);
                    (b.ptr, b.layout) = (ptr, layout);
                    in_bounds(b);
                    b.assert_intact(kept);
                    b.tag = tag;
                    b.fill();
                }
            }
            _ => {}
        }
        heap.check();
    }
    for b in live.drain(..) {
        b.assert_intact(b.layout.size());
        // SAFETY: live, and removed from the model.
        unsafe { heap.dealloc(b.ptr, b.layout) };
        heap.check();
    }
    assert_eq!(heap.stats(), fresh, "memory was not fully returned");
}

fn ops() -> impl Strategy<Value = Vec<Op>> {
    prop::collection::vec(op(), 1..if cfg!(miri) { 40 } else { 300 })
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: if cfg!(miri) { 2 } else { 1500 },
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn documented_set_up(ops in ops()) { exercise::<{ 32 << 10 }, 16, 1024>(&ops); }

    #[test]
    fn bookkeeping_spans_pages(ops in ops()) { exercise::<{ 64 << 10 }, 8, 256>(&ops); }

    #[test]
    fn large_pages(ops in ops()) { exercise::<{ 256 << 10 }, 32, 4096>(&ops); }

    #[test]
    fn a_single_block_size(ops in ops()) { exercise::<{ 8 << 10 }, 512, 1024>(&ops); }

    #[test]
    fn whole_pages_only(ops in ops()) { exercise::<{ 32 << 10 }, 1024, 1024>(&ops); }
}
