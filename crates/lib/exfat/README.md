# exfat

exFAT for embedded flight recorders. `no_std`, no allocator, no panics.

Derived from [ninjasource/exfat-slim](https://github.com/ninjasource/exfat-slim)
by David Haig, at `2ffd2c2aec0a329cadc0c64594b1e83ce05b43f4`, Apache-2.0
(`LICENSE` and `NOTICE` alongside). Each source file that derives from it states
that Helsing changed it.
It has diverged enough that treating it as a vendored dependency would understate
both what changed and what we have taken on: it now carries its own validation,
its own proofs, its own fuzz target, and a dozen fixed defects that a card in
service would have hit. It is ours to maintain.

The crate is blocking (SPH-LIB-EXFAT-001): each operation returns when the block
device has completed it, and the crate runs in a Sophron task with no executor.

## What it has to do

The recorder writes one growing file per flight and, when the card fills, deletes
the oldest to make room. Configuration and parameters will live here too, which
is a different pattern: many small files, repeatedly overwritten, truncated, and
replaced by write-new-then-rename. So the working set is create, append, flush,
close, enumerate, read, delete and rename — on a card that fragments as soon as
reclaiming starts leaving holes.

Three constraints shape everything here, and all three are enforced mechanically
by `just storage-guard` (SPH-LIB-EXFAT-002):

**It must not allocate.** There is no `alloc` feature. A Sophron system has no
heap. The guard greps the built rlib for
allocator symbols, so the property is checked rather than promised.

**It must not panic.** A panic reading a card stops the recorder task, and in a
system without task isolation it takes the sensors and actuators down with the
recorder (SPH-LIB-EXFAT-005). The
guard greps the source for panic macros, asserts and unwraps — an assertion on a
value read off a card is as much a halt as a `panic!`, and three were found
hiding behind a narrower pattern. A Sophron build keeps
`overflow-checks = true`, so an unchecked shift or subtraction on a value read off
the card is a live panic rather than a wrap.

**A card is untrusted input.** It is removable, it outlives the software, and
anything may have written it. Every cluster id is bounded at both ends before it
becomes a sector, chain traversal is bounded, the boot sector's regions are
checked against each other and against the device size, and directory entry sets
are checksum-verified as they are read.

## How it is verified

Five layers, because no one of them reaches the whole surface.

**Unit tests** (the `tests.rs` file of each module, run by `cargo test -p hs-sophron-exfat`). The pieces whose
edges are cheaper to reach by construction than by arranging a volume that has
them: the allocator's scan across a bitmap-sector boundary and into the padding
past the heap, the FAT's bounds, the boot sector's rejections, the cursor
arithmetic at a cluster boundary, the entry-type dispatch and the UTF-16 decode.
They build the structure the test is about rather than a card that happens to
contain it. The panic guard skips the test files, because a test asserts.

**Proofs** (`src/proofs.rs`, HA-PANIC-EVIDENCE). The fixed-size on-disk structures are
flat byte arrays, so Kani ranges over every possible one rather than sampling: a
512-byte boot sector validates and decodes without panicking, every 32-byte
directory entry decodes whatever type it claims to be, and the entry-type dispatch
treats every byte with the in-use bit clear as free. Run with `cd crates/lib/exfat && cargo kani`. Not
decorative — reverting the geometry check makes the boot-sector proof fail with
the exact shift overflow that halted the board on a 64 GB card.

**Fuzzing** (`fuzz/fuzz_targets/exfat_volume.rs` at the repository root). The paths that
traverse a volume take a block device rather than a slice, and the input decides
how far the traversal goes, so they do not discharge as proofs. The target
presents arbitrary bytes as a card and does what the recorder does — mount,
enumerate, open, read. A rejected volume is a pass; a panic is the bug. Run with
`just fuzz-seed && just fuzz exfat_volume`.

**Fault injection and scenarios** (`crates/lib/storage/src/format/tests/`). A full directory, a
full volume, a card pulled mid-write, a fragmented volume, a corrupt boot sector,
a blank card, a dead card. Then the scenarios a recorder's card actually sees:
sessions accumulating and being reclaimed, five hundred small appends, appends on
a cluster boundary, in-place config rewrites, write-new-then-rename replacement,
create/delete churn, long names, hash collisions, 128 KB clusters, nested
directories created and taken apart again, and seeking through a file that has
fragmented. An `Fsck` reads
the raw volume back independently of the filesystem after each one and asserts no
cluster is owned twice, every owned cluster is inside the heap and marked
allocated, no chain revisits a cluster, and every entry-set checksum matches a
spec-derived computation.

**Interop** (`crates/lib/storage/src/format/tests/interop.rs`). Everything above checks this code
against itself and against the specification, which is necessary and not
sufficient — the reason to write exFAT at all is that a card can be pulled and
read on a laptop. So a volume is written to a file and handed to the host's own
tooling: `fsck_exfat`/`fsck.exfat`, and on macOS a real mount through the kernel's
driver, reading the recordings back byte for byte.

Power-loss ordering is covered in `crates/lib/storage/src/format/tests/ordering.rs`: the card is
cut off after every prefix of a write and must still mount and never claim more
bytes than arrived.

## Design history

The defects fixed on the way here are the reasoning behind a lot of what this
crate does — the bounds checks, the named helpers, the tests that look
over-specific. They are kept in [`HISTORY.md`](HISTORY.md) rather than here,
because they explain *why* rather than *what*, and because the list only grows.

## Known limitations

**Non-zero truncation is unsupported.** `truncate_file` returns `Unsupported` for
any non-zero length. The config pattern does not need it — rewriting a file whole
is a truncate to zero, and the atomic form does not truncate at all — and a
partial implementation is a way to leave a chain and a length disagreeing.
Truncate-to-zero works and is tested.

**Only the first sector of the root is scanned** for the bitmap, up-case and label
entries at mount. Fine for every formatter we know of; a card with a volume GUID
and padding entries ahead of them would fail to mount.

**Non-BMP filenames** error rather than encode. They do not panic, and a
recorder's names are ASCII.

**Compressed up-case tables are not expanded.** The table is read as stored. The
formatter in `storage` writes the specification's recommended table, whose
leading entries are literal, so the ASCII range a reader needs is directly
present.

**No Windows or Linux interop check yet,** and no real card. macOS mounts what we
write and reads it back, and its `fsck_exfat` is quiet on it; nothing else has
seen a volume from this stack, and only disk images have been tested.
