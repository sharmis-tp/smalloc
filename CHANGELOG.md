# Changelog

This project follows [Semantic Versioning](https://semver.org).

## [0.2.1] - 2026-12-24

### Changed

- The package is now published as `smalloc-solana`. The library is still
  imported as `smalloc`, and the code is the same as in 0.2.0.

## [0.2.0] - 2026-12-23

The internals were rewritten. **Users of 0.1.x should upgrade.**

### Fixed

- Sizes were truncated to 32 bits. A 3 GiB request returned a 16-byte block.
- Requests larger than the heap could return an address outside it.
- Alignment was ignored.
- Pages used for small blocks could never be used for another size again.
- Initialisation overwrote part of the page table.
- A debugging message was printed on first use.

### Added

- `Heap`, for running the allocator over any region, and `Heap::stats`.
- Large blocks resize in place when possible.
- `no_std` support.

### Changed

- `START` must be a multiple of `PAGE_SIZE`, which must be a power of two.
- Requires Rust 1.79.

### Removed

- The `dynamic_start` feature, which changed the signature of `new`. Use `Heap`.

## [0.1.2] - 2022-10-22

Last version of the original design.
