//! Compares Smalloc with 0.1.2, Solana's bump allocator and the system's.
//!
//! The usable-memory table is deterministic. Timings are for the host CPU and
//! only rank the allocators; they are not Solana compute units.
#![allow(missing_docs, clippy::undocumented_unsafe_blocks)]

mod common;

use common::{legacy, Bump};
use smalloc::Heap;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    hint::black_box,
    time::Instant,
};

const LENGTH: usize = 32 * 1024;
type A<'a> = &'a dyn GlobalAlloc;

struct New(Heap<LENGTH, 16, 1024>);

unsafe impl GlobalAlloc for New {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        unsafe { self.0.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { self.0.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        unsafe { self.0.realloc(p, l, n) }
    }
}

fn layout(size: usize) -> Layout {
    Layout::from_size_align(size, 8).unwrap()
}

/// Runs `f` on a fresh, zeroed heap.
fn on<T>(which: &str, f: impl FnOnce(A<'_>) -> T) -> T {
    let region = Layout::from_size_align(LENGTH, 4096).unwrap();
    unsafe {
        let base = System.alloc_zeroed(region);
        let start = base as usize;
        let out = match which {
            "smalloc 0.2" => f(&New(Heap::new(base))),
            "smalloc 0.1.2" => f(&legacy::Smalloc::<1024, LENGTH, 16, 1024>::new(start)),
            "bump" => f(&Bump {
                start,
                length: LENGTH,
            }),
            _ => f(&System),
        };
        System.dealloc(base, region);
        out
    }
}

/// Allocates `size` until refused.
fn fill(a: A<'_>, size: usize) -> Vec<*mut u8> {
    let next = || Some(unsafe { a.alloc(layout(size)) }).filter(|p| !p.is_null());
    std::iter::from_fn(next).collect()
}

fn free(a: A<'_>, size: usize, blocks: impl IntoIterator<Item = *mut u8>) {
    let l = layout(size);
    blocks.into_iter().for_each(|p| unsafe { a.dealloc(p, l) });
}

/// Largest whole number of KiB that can be allocated now. 0.1.2 misbehaves
/// above the heap size, so the search stops below it.
fn largest(a: A<'_>) -> usize {
    let fits = |k: &usize| {
        let l = layout(k * 1024);
        let p = unsafe { a.alloc(l) };
        if !p.is_null() {
            unsafe { a.dealloc(p, l) };
        }
        !p.is_null()
    };
    (1..32).rev().find(fits).unwrap_or(0)
}

fn usable(which: &str) -> [usize; 5] {
    [
        on(which, |a| fill(a, 16).len()),
        on(which, largest),
        on(which, |a| {
            let b = fill(a, 16);
            free(a, 16, b);
            largest(a)
        }),
        // One long-lived block among many short-lived ones.
        on(which, |a| {
            let mut b = fill(a, 32);
            b.swap_remove(b.len() / 2);
            free(a, 32, b);
            largest(a)
        }),
        // A phase of small objects, then one of medium ones.
        on(which, |a| {
            for _ in 0..4 {
                for size in [24, 100, 400] {
                    let b = fill(a, size);
                    free(a, size, b);
                }
            }
            fill(a, 200).len()
        }),
    ]
}

type Workload = (&'static str, usize, fn(A<'_>));

/// Name, operations per run, and body. Bodies fit all allocators' heaps.
const WORKLOADS: [Workload; 4] = [
    ("Allocate 200 × 64 B", 200, |a| {
        for _ in 0..200 {
            black_box(unsafe { a.alloc(layout(64)) });
        }
    }),
    ("Allocate and free 64 B", 200, |a| {
        for _ in 0..100 {
            let p = black_box(unsafe { a.alloc(layout(64)) });
            unsafe { a.dealloc(p, layout(64)) };
        }
    }),
    ("Mixed sizes, freed in reverse", 160, |a| {
        let sizes = |i: usize| layout([24, 40, 100, 250][i % 4]);
        let mut live = [std::ptr::null_mut(); 80];
        for (i, p) in live.iter_mut().enumerate() {
            *p = black_box(unsafe { a.alloc(sizes(i)) });
        }
        for (i, p) in live.iter().enumerate().rev() {
            unsafe { a.dealloc(*p, sizes(i)) };
        }
    }),
    ("Grow a buffer to 8 KiB by doubling", 10, |a| {
        let mut size = 16;
        let mut p = unsafe { a.alloc(layout(size)) };
        while size < 8192 {
            p = black_box(unsafe { a.realloc(p, layout(size), size * 2) });
            size *= 2;
        }
    }),
];

/// Nanoseconds per operation: the best of many runs, each on a fresh heap.
fn time(which: &str, ops: usize, f: fn(A<'_>)) -> f64 {
    let run = |_| {
        on(which, |a| {
            // Leave one-time set-up out of the measurement.
            black_box(unsafe { a.alloc(layout(16)) });
            let t = Instant::now();
            f(a);
            t.elapsed().as_nanos() as f64
        })
    };
    (0..20_000).map(run).fold(f64::MAX, f64::min) / ops as f64
}

fn main() {
    let ours = ["smalloc 0.2", "smalloc 0.1.2", "bump"];
    println!("32 KiB heap, 16-byte minimum, 1 KiB pages\n");
    println!("| Usable memory | {} |", ours.join(" | "));
    println!("|---|---:|---:|---:|");
    let columns = ours.map(usable);
    let rows = [
        "16 B blocks that fit",
        "Largest allocation, fresh heap (KiB)",
        "… after filling with 16 B blocks and freeing them (KiB)",
        "… with one 32 B block still live (KiB)",
        "200 B blocks that fit after other sizes came and went",
    ];
    for (i, row) in rows.iter().enumerate() {
        println!(
            "| {row} | {} | {} | {} |",
            columns[0][i], columns[1][i], columns[2][i]
        );
    }
    let all = ["smalloc 0.2", "smalloc 0.1.2", "bump", "system"];
    println!("\n| ns per operation (host) | {} |", all.join(" | "));
    println!("|---|---:|---:|---:|---:|");
    for (name, ops, f) in WORKLOADS {
        let t = all.map(|a| format!("{:.1}", time(a, ops, f)));
        println!("| {name} | {} |", t.join(" | "));
    }
}
