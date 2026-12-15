//! Path splitting, the name hash, and the name-entry chunker.
//!
//! All three are reached by every path that names a file, and all three do
//! arithmetic that wraps or slices by construction — so the edges are where a wrong
//! answer becomes an unfindable file or a halt (SPH-LIB-EXFAT-005).

use super::*;

/// Where a path divides into the directory that holds a name and the name itself.
#[test]
fn a_path_splits_at_its_last_separator() {
    assert_eq!(split_path("log.mcap"), ("", "log.mcap"));
    assert_eq!(split_path("/log.mcap"), ("", "log.mcap"));
    assert_eq!(split_path("sessions/log.mcap"), ("sessions", "log.mcap"));
    assert_eq!(split_path("/a/b/c/log.mcap"), ("/a/b/c", "log.mcap"));
    // Both separators the rest of the crate accepts.
    assert_eq!(split_path(r"a\b\log.mcap"), (r"a\b", "log.mcap"));
    // A trailing separator names a directory and no file.
    assert_eq!(split_path("sessions/"), ("sessions", ""));
    assert_eq!(split_path(""), ("", ""));
    // Surrounding space is not part of either half.
    assert_eq!(
        split_path("  sessions / log.mcap "),
        ("sessions", "log.mcap")
    );
}

/// How many 32-byte entries a name needs: one file entry, one stream extension, and
/// one name entry per fifteen UTF-16 code units. Undercounting by one leaves the set
/// claiming fewer entries than were written, and the directory stops validating.
#[test]
fn a_name_claims_the_entries_it_needs() {
    assert_eq!(calc_dir_entry_set_len(0), 2);
    assert_eq!(calc_dir_entry_set_len(1), 3);
    assert_eq!(calc_dir_entry_set_len(15), 3);
    assert_eq!(calc_dir_entry_set_len(16), 4);
    assert_eq!(calc_dir_entry_set_len(30), 4);
    assert_eq!(calc_dir_entry_set_len(31), 5);
}

/// The hash is a 16-bit accumulator and the carry out of it is the rotation, not an
/// overflow. A plain add halts on the first name whose hash happens to carry, which
/// this firmware builds with overflow checks on to catch.
#[test]
fn the_name_hash_carries_rather_than_overflowing() {
    let table = UpcaseTable::default();

    let (_hash, count) = encode_utf16_upcase_and_hash("log.mcap", &table);
    assert_eq!(count, 8);

    // A long run of high bytes is what drives the accumulator round; the assertion
    // is that it returns at all.
    let (_hash, count) = encode_utf16_upcase_and_hash("\u{ffff}".repeat(64).as_str(), &table);
    assert_eq!(count, 64);
}

/// The hash is over the up-cased name, so names differing only in case collide by
/// design — that is how a case-insensitive lookup finds a file it did not create.
#[test]
fn the_name_hash_ignores_case() {
    let table = UpcaseTable::default();
    let (lower, _) = encode_utf16_upcase_and_hash("log.mcap", &table);
    let (upper, _) = encode_utf16_upcase_and_hash("LOG.MCAP", &table);
    let (mixed, _) = encode_utf16_upcase_and_hash("Log.McAp", &table);
    assert_eq!(lower, upper);
    assert_eq!(lower, mixed);

    let (other, _) = encode_utf16_upcase_and_hash("log.mcap2", &table);
    assert_ne!(lower, other);
}

/// The chunker hands out whole chunks and then the short last one. Returning `None`
/// the moment a chunk fills drops the unit it had just taken, and a name longer than
/// one chunk then writes no name entries at all — the set claims the entries its
/// length needs, the checksum covers the two that were written, and the file is
/// unfindable in a directory that no longer validates.
#[test]
fn the_chunker_yields_every_code_unit() {
    let name = "0123456789ABCDEFGHIJ"; // twenty units: fifteen, then five
    let mut chunks = Utf16Chunks::new(name);
    let mut chunk = [0u16; 15];

    assert_eq!(chunks.next_chunk(&mut chunk), Some(15));
    assert_eq!(
        alloc::string::String::from_utf16(&chunk).unwrap(),
        "0123456789ABCDE"
    );

    assert_eq!(chunks.next_chunk(&mut chunk), Some(5));
    assert_eq!(
        &chunk[..5],
        "FGHIJ".encode_utf16().collect::<alloc::vec::Vec<_>>()
    );
    // The tail of a short chunk is cleared, so the entry carries no stale units.
    assert!(chunk[5..].iter().all(|&u| u == 0));

    assert_eq!(chunks.next_chunk(&mut chunk), None);
}

/// A name that is an exact multiple of the chunk size ends after its last full
/// chunk rather than yielding an empty one.
#[test]
fn a_name_filling_its_last_chunk_ends_there() {
    let mut chunks = Utf16Chunks::new("012345678901234");
    let mut chunk = [0u16; 15];
    assert_eq!(chunks.next_chunk(&mut chunk), Some(15));
    assert_eq!(chunks.next_chunk(&mut chunk), None);
}

/// An empty name yields nothing at all.
#[test]
fn an_empty_name_yields_no_chunks() {
    let mut chunks = Utf16Chunks::new("");
    let mut chunk = [0u16; 15];
    assert_eq!(chunks.next_chunk(&mut chunk), None);
}
