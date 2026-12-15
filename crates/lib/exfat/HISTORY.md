# exfat — design history

Why this crate looks the way it does. Every entry below was a live defect,
inherited or introduced, and most would have surfaced only in service — which is
the point of writing them down: each one is the reason some bound, helper, or
apparently over-specific test exists, and deleting the explanation is how those
get "simplified" away again.

The starting point was
[ninjasource/exfat-slim](https://github.com/ninjasource/exfat-slim) at
`2ffd2c2aec0a329cadc0c64594b1e83ce05b43f4`. It was a reasonable base and is
honestly described by its author as an in-progress subset; nothing here is a
criticism of it, and none of these were found by reading.

## Bitmap addressing was off by a factor of eight
 A bitmap sector was treated as
describing `SIZE` clusters rather than `SIZE * 8` — bytes where bits were meant.
Past cluster ~514, which is every real card, allocations marked no bits at all and
the same clusters were handed to file after file. Hence `clusters_per_sector` as a
named function with a comment rather than an inline expression.

## Cluster ids were bounded at one end
 `get_heap_sector_id` rejected ids below
the heap but not at or past its end, so a corrupt chain, a truncated directory
entry, or the padding bits at the tail of the allocation bitmap all became a
sector somewhere off the volume and were then read *or written*. Hence
`cluster_count` in the mounted geometry, `is_valid_cluster`, and the mount-time
check that the bitmap is long enough to describe the cluster count the boot sector
claims.

## Deleting a file leaked its directory slot, twice over
 `delete_inner` freed
`secondary_count` entries where a set is `secondary_count + 1`, leaving the name
entry in use; and `EntryType::from` recognised only an all-zero byte as free, so
even the entries it did free read back as occupied. Reclaiming therefore freed
clusters but never directory slots, and a recorder would have sat at "full" with a
card that had space on it — the exact situation reclaiming exists to get out of.
Hence the in-use-bit test, and the proof that pins it.

## Writes sized their allocation from the wrong number
 `File::write` computed
what to allocate from the file's length rather than from the cursor and what the
file already owned, and credited itself a full free cluster that did not exist
when the file was empty. An 8 KB write into a fresh file on 4 KB clusters
allocated one cluster and then failed at the boundary — after allocating.

## Several ways to write the right bytes to the wrong place
 A write whose tail
crossed a cluster boundary without being a whole number of sectors wrote that tail
at the start of the cluster it had just left. Reopening a file whose length was an
exact multiple of the cluster size appended over its own last cluster. `rename`
freed the old entry set by zeroing it — and zero is the end-of-directory marker,
so every file after it vanished and its space was reissued over them. A newly
extended chain was left unterminated. The directory iterator read one sector past
every cluster before following the chain.

## Files that could not be found
 Name-hash collisions ended the directory search
instead of continuing it, and `00000001.mcap` and `00000040.mcap` collide — with a
root sized for a thousand sessions, a collision is certain. Names of sixteen
characters or more wrote no name entries at all, because the chunker returned
"done" on a full chunk and dropped the unit it had just taken. The exFAT name hash
added without wrapping, which is correct only where overflow checks are off.

## Truncation leaked whole files
 `truncate_file` zeroed the length before
reading the chain, so a contiguous file's chain came out empty and nothing was
freed — every truncating open leaked the file.

## Panics reachable without a corrupt card
 `1 << sectors_per_cluster_shift`
overflowed for 128 KB clusters, which is what every formatter picks above 32 GB,
so mounting a 64 GB card halted the board. A volume label of eleven CJK characters
overflowed a 22-byte buffer at mount, because `heapless::String::from_iter`
unwraps every push.

## A contiguous run was bounded at neither end
 A file without a FAT chain is a first
cluster and a length, and each user of the run adds the two. An entry set with a
valid checksum but a first cluster near `u32::MAX` overflowed that sum when the
file was opened to append, and the overflow check halted the task. Hence the
check in `get_stored_chain` that the first and the last cluster of the run are
both in the heap. A test that forges the entry found it; the panic guard does not
see arithmetic overflow.


## How they were found

Almost none by inspection. The count, roughly:

- **The round-trip test** — format a volume, then mount it with the filesystem
  that has to read it — found the name-hash wrapping bug on its first run.
- **The fault-injection tests** found the boot-sector validator accepting
  near-misses, both halves of the directory-slot leak, and the iterator reading
  past each cluster.
- **The interop test** — hand a volume to the operating system — found the boot
  checksum, which every test written against our own implementation had agreed
  with, because they computed it the same wrong way.
- **The scenario tests** (sessions accumulating, config rewrites, rename
  replacement) found the write-tail misplacement, the cluster-boundary reopen, the
  rename zeroing, and the hash collisions.
- **Kani** found nothing new, because the geometry overflow it proves against had
  already been found by a corrupt-boot-sector test — but it is what keeps that
  class closed, and reverting the fix makes the proof fail with the exact
  overflow.

The lesson worth keeping: a test that mirrors the implementation agrees with the
implementation and with nothing else. The checks that paid were the ones with an
independent oracle — the specification's own pseudocode, the operating system, a
raw-volume fsck that does not use the filesystem to read the volume.
