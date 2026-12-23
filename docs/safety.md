# Safety and failure

## What the caller must guarantee

- The region is zeroed, valid and used by nothing else. Solana ensures this.
- One thread. There is no locking. `Smalloc` does implement `Sync`, because
  `static` requires it, so the compiler **will not** stop you from misusing it
  in a threaded program.
- The usual allocator rules: free each block once, with its original layout.

## What Smalloc guarantees

- A returned block is aligned, inside the region, and overlaps no other block.
- A request that cannot be met returns null. It never panics or unwinds. In a
  Solana program, Rust's standard out-of-memory handler then aborts the
  transaction.
- A failed `realloc` leaves the original block untouched.

## What it does not detect

Double frees, use after free, and overruns. Block links live inside freed
blocks, so writing to freed memory can corrupt the allocator. Debug builds
check that a freed pointer belongs to a page of the right kind, which catches
some mistakes.

## How this is checked

- Each `unsafe` block states why it is sound; Clippy enforces that a comment exists.
- Property tests run random allocations, frees and resizes over five
  configurations. After every step they verify the bookkeeping, and they check
  alignment, bounds and block contents throughout. At the end all memory must
  have been returned.
- The same tests run under Miri with strict provenance.
- Each bug fixed in 0.2.0 has its own regression test.

It has not been fuzzed on the Solana VM or audited.
