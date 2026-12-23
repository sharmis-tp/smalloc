# 1. Free lists per page

**Context.** Version 0.1 kept one free list per block size, across all pages.
It could not tell when a page had become empty, so pages were never reused for
other sizes. Filling the heap with 16-byte blocks and freeing them all left a
heap that could not satisfy a 32-byte request.

**Decision.** Each page has its own free list and a count of live blocks. When
the count reaches zero the page is free. Pages with room are linked into a list
per block size.

**Alternatives.**

- *Keep the shared list and add counts.* Emptying a page would mean searching
  the shared list for its blocks, which could take thousands of steps.
- *Buddy allocator.* Merges neighbours naturally, but large blocks must also be
  powers of two, which wastes too much of a 32 KiB heap.
- *First-fit with block headers.* Packs odd sizes better, but adds a header to
  every block and has unpredictable search times.
- *Keep one empty page per size.* Avoids releasing and retaking a page when a
  program allocates and frees in a loop, but can hold back 6 of 31 pages.

**Consequences.** Page records grew from 1 to 12 bytes. An isolated allocate
and free is slower than before; see [performance](../performance.md).

Blocks are carved from a page only as needed, so taking a page costs a few
writes. Version 0.1 wrote a link into every block of the page first.
