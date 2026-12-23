# Performance

Run `cargo bench` to reproduce. Everything uses the documented set-up: a
32 KiB heap, 16-byte minimum and 1 KiB pages.

## Usable memory

These figures are deterministic. "bump" is the strategy of Solana's default
allocator, which never frees.

| Usable memory | smalloc 0.2 | smalloc 0.1.2 | bump |
|---|---:|---:|---:|
| 16 B blocks that fit | 2023 | 2042 | 2047 |
| Largest allocation, fresh heap (KiB) | 31 | 31 | 31 |
| … after filling with 16 B blocks and freeing them (KiB) | 31 | 0 | 0 |
| … with one 32 B block still live (KiB) | 15 | 0 | 0 |
| 200 B blocks that fit after other sizes came and went | 124 | 0 | 0 |

- Bookkeeping costs about 1% of capacity compared with 0.1.2.
- Version 0.1.2 kept a page for one block size for ever. After a burst of small
  objects, nothing larger could be allocated.
- One surviving small block still pins its page. It can split the largest free
  run, as the fourth row shows. Blocks cannot be moved, so this is inherent.

## Speed

Measured 2026-12-23 with rustc 1.100.1 on an AMD EPYC Milan virtual machine.
Best of 20,000 runs, in nanoseconds per operation:

| ns per operation (host) | smalloc 0.2 | smalloc 0.1.2 | bump | system |
|---|---:|---:|---:|---:|
| Allocate 200 × 64 B | 5.5 | 3.8 | 1.9 | 14.0 |
| Allocate and free 64 B | 6.0 | 2.9 | 1.7 | 5.5 |
| Mixed sizes, freed in reverse | 5.9 | 4.8 | 2.8 | 8.9 |
| Grow a buffer to 8 KiB by doubling | 25.9 | 28.9 | 13.9 | 32.0 |

Version 0.2 is slower than 0.1.2 for a lone allocate-and-free pair, because the
page is released and taken again each time. That is the price of returning
memory promptly.

**These are not Solana compute units**, which have not been measured. They
rank the allocators on a desktop-class CPU with caches and branch prediction;
the Solana VM charges per instruction. Measure your own program before choosing.

If a program allocates little and fits in the heap without freeing, the
default allocator is cheaper. Smalloc is for programs that run out of heap.
