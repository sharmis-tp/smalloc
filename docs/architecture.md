# Architecture

## Layout

The heap is divided into equal pages. With the documented set-up (32 KiB heap,
16-byte minimum, 1 KiB pages):

```text
page 0                          page 1    page 2         page 30   page 31
+--------------------+--------+---------+---------+- ... -+---------+---------+
| bookkeeping, 398 B | 16 B   | small   | small   |       | large   | large   |
|                    | blocks | blocks  | blocks  |  free | block   | block   |
+--------------------+--------+---------+---------+- ... -+---------+---------+
                               small pages grow →              ← large runs grow
```

Bookkeeping:

```text
offset 0    init flag                      u16
offset 2    list head per block size       u16 × 6
offset 14   page record                    12 bytes × 32

page record: kind | used | carved | free | prev | next      (u16 each)
```

The records take about 1.2% of the heap. The unused end of the last bookkeeping
page holds minimum-size blocks.

## Requests

```mermaid
flowchart TD
    R[Request: size, alignment] --> N[need = larger of size, alignment, MIN]
    N -->|need ≤ half a page| S[Round up to a power of two]
    N -->|otherwise| L[Round up to whole pages]
    S --> P{Page of this size with room?}
    P -->|yes| B[Reuse a freed block, or carve the next]
    P -->|no| F[Take the lowest free page] --> B
    L --> T[Highest run of free pages, suitably aligned]
```

**Alignment.** A block of size *s* starts at a multiple of *s*, and pages are
aligned to their own size. Rounding a small request up to its alignment is
therefore enough. Large runs are searched for a suitably aligned start.

**Freeing.** A freed block goes on its page's own free list, stored inside the
freed blocks. When a page has no live blocks left, it becomes free for any use.
Adjacent free pages need no merging, because runs are found by scanning.

**Resizing.** Nothing moves if the block size stays the same. Large blocks
shrink in place, and grow in place if the pages after them are free.

## Costs

| Operation | Time |
|---|---|
| Small allocation, page available | Constant |
| Small allocation, new page needed | Proportional to page count |
| Large allocation | Proportional to page count |
| Free, small | Constant |
| Free, large | Proportional to the pages freed |

Rounding to powers of two wastes up to half of a small block, and rounding to
pages up to half of a page-sized one.
