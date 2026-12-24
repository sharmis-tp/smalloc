# smalloc

A small memory allocator for Solana programs. The default allocator never
frees; this one does, with about 400 bytes of bookkeeping. `no_std`, no
dependencies.

| 32 KiB heap | smalloc | Default (bump) |
|---|---:|---:|
| Largest allocation after filling with 16 B blocks and freeing them | 31 KiB | 0 |
| 200 B blocks that fit after other sizes came and went | 124 | 0 |

Use it if your program runs out of heap. If it doesn't, the default is faster.

## Quick start

```toml
[dependencies]
smalloc-solana = "0.2"

[features]
default = ["custom-heap"]   # stops the SDK installing its own allocator
custom-heap = []
```

Next to your entrypoint:

```rust
use smalloc::Smalloc;

const HEAP_START: usize = 0x3_0000_0000;
const HEAP_LENGTH: usize = 32 * 1024;

// Start, length, smallest block, page size.
#[cfg(target_os = "solana")]
#[global_allocator]
static ALLOC: Smalloc<HEAP_START, HEAP_LENGTH, 16, 1024> = Smalloc::new();
```

Invalid parameters are compile errors. If your transactions request a larger
heap, raise `HEAP_LENGTH` to match. Every transaction must then request it.

**Single-threaded only**: do not use it as a global allocator outside Solana.

## How it works

The heap is split into pages. A page holds either equal blocks of one
power-of-two size or part of a large allocation. Each page tracks its own free
blocks, so it can be reused for anything as soon as it empties. Small pages
fill from the bottom and large blocks from the top, which keeps free space
together. See [architecture](docs/architecture.md).

## Upgrading from 0.1

**Upgrade if you use 0.1.x: it has memory-safety bugs.** Versions from 0.2 are
published as [`smalloc-solana`](https://crates.io/crates/smalloc-solana). The
old `smalloc` crate stays at 0.1.2, because I no longer have access to the
account that owns it (`oxfeeefeee`, my former name). Very large requests
could return a tiny block, requests larger than the heap could return an
address outside it, and alignment was ignored. See the [changelog](CHANGELOG.md).

Replace the dependency; `use smalloc::Smalloc` and the type are unchanged. The `dynamic_start` feature is gone; use
`Heap` to run the allocator in host tests.

## Testing

```sh
cargo test                       # property and regression tests
cargo bench                      # usable memory and speed
MIRIFLAGS="-Zmiri-disable-isolation -Zmiri-strict-provenance" \
  cargo +nightly miri test --lib --test regressions
```

## Status

Tested on the host only, including at Solana's heap address. It has not been
measured in compute units, run on-chain by this test suite, or audited.

## Documentation

- [Architecture](docs/architecture.md)
- [Safety and failure](docs/safety.md)
- [Performance and fragmentation](docs/performance.md)
- [Decision: free lists per page](docs/decisions/0001-per-page-free-lists.md)

## Licence

MIT
