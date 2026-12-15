//! Entry-type dispatch and the UTF-16 decode, over bytes a card can actually hold.
//!
//! The type byte and the name bytes are the two places a directory entry decides
//! what it is, and both are read before anything about the entry has been
//! established. The proofs in `src/kani/` range over every possible entry; these
//! pin the specific values whose handling is a decision rather than a bound.

use super::*;

/// Every type the format names, and the round trip back to the byte. A type that
/// decodes to one variant and serialises as another rewrites entries on the card as
/// a different kind of thing.
#[test]
fn every_named_entry_type_round_trips() {
    let named = [
        (0x00u8, EntryType::UnusedOrEndOfDirectory),
        (0x81, EntryType::AllocationBitmap),
        (0x82, EntryType::UpcaseTable),
        (0x83, EntryType::VolumeLabel),
        (0x85, EntryType::FileAndDirectory),
        (0xA0, EntryType::VolumeGuid),
        (0xA1, EntryType::TexFATPadding),
        (0xC0, EntryType::StreamExtension),
        (0xC1, EntryType::Filename),
    ];

    for (byte, expected) in named {
        let decoded: EntryType = byte.into();
        assert_eq!(decoded, expected, "byte {byte:#04x}");
        assert_eq!(decoded.serialize(), byte, "byte {byte:#04x}");
    }
}

/// Bit 7 is InUse, and an entry with it clear is free whatever the rest of the byte
/// says. Deletion writes 0x01, so reading only an all-zero byte as free would leave
/// every deleted entry looking like an in-use reserved type — the slot never reused,
/// and a full directory that reclaiming cannot make room in.
#[test]
fn a_type_byte_without_the_in_use_bit_is_free() {
    for byte in 0u8..=0x7f {
        let decoded: EntryType = byte.into();
        assert_eq!(
            decoded,
            EntryType::UnusedOrEndOfDirectory,
            "byte {byte:#04x} with the in-use bit clear"
        );
    }
}

/// A type this implementation does not know, with the in-use bit set. It is somebody
/// else's entry and is carried through rather than reinterpreted or discarded.
#[test]
fn an_unknown_in_use_type_is_reserved() {
    for byte in [0x80u8, 0x84, 0x86, 0xA2, 0xC2, 0xFF] {
        let decoded: EntryType = byte.into();
        assert_eq!(decoded, EntryType::Reserved(byte), "byte {byte:#04x}");
        assert_eq!(decoded.serialize(), byte);
    }
}

/// An end-of-directory marker is an entry of nothing but zeros. Any set bit makes it
/// an entry, and stopping the scan early on one loses every file after it.
#[test]
fn only_an_all_zero_entry_ends_the_directory() {
    assert!(is_end_of_directory(&[0; 32]));

    for at in 0..32 {
        let mut entry = [0u8; 32];
        entry[at] = 1;
        assert!(!is_end_of_directory(&entry), "byte {at} set");
    }
}

/// Text that fits, decoded from the little-endian pairs the format stores.
#[test]
fn a_name_that_fits_decodes() {
    let mut bytes = alloc::vec::Vec::new();
    for unit in "LOG_0001.MCAP".encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }

    let decoded: heapless::String<32> = decode_utf16_le(&bytes).unwrap();
    assert_eq!(decoded.as_str(), "LOG_0001.MCAP");
}

/// An unpaired surrogate. It is not a character, and a card can carry one — so it is
/// an error rather than a replacement character silently substituted into a name
/// that will not match itself again.
#[test]
fn an_unpaired_surrogate_is_refused() {
    let bytes = [0x00, 0xD8, 0x41, 0x00]; // lone high surrogate, then 'A'
    let decoded: Result<heapless::String<32>, _> = decode_utf16_le(&bytes);
    assert!(
        matches!(decoded, Err(Error::InvalidUtf16String { .. })),
        "{decoded:?}"
    );
}

/// Text longer than the buffer it decodes into. A volume label is eleven UTF-16
/// units, which is up to thirty-three UTF-8 bytes; the buffer is smaller than that,
/// so a label in a non-Latin script reaches this and must not halt the board.
#[test]
fn text_too_long_for_the_buffer_is_refused() {
    let mut bytes = alloc::vec::Vec::new();
    for unit in "ABCDEFGHIJ".encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }

    let decoded: Result<heapless::String<4>, _> = decode_utf16_le(&bytes);
    assert!(
        matches!(decoded, Err(Error::InvalidUtf16String { .. })),
        "{decoded:?}"
    );
}

/// A trailing odd byte. The decode reads pairs, and the leftover is not half a
/// character — it is a truncated entry, and the units that did arrive are what the
/// name is.
#[test]
fn an_odd_trailing_byte_is_dropped() {
    let bytes = [0x41, 0x00, 0x42, 0x00, 0x43]; // "AB", then a lone byte
    let decoded: heapless::String<8> = decode_utf16_le(&bytes).unwrap();
    assert_eq!(decoded.as_str(), "AB");
}

/// The entry-set checksum skips the two bytes it lives in, for the file/directory
/// entry only. Folding them in makes the set's own checksum part of its input, so no
/// set ever validates.
#[test]
fn the_set_checksum_skips_its_own_bytes() {
    let mut entry = [0u8; 32];
    entry[0] = 0x85;
    entry[2] = 0xAB; // checksum field, low byte
    entry[3] = 0xCD; // checksum field, high byte

    let mut with = SetChecksum::new();
    with.add(&entry, true);

    let mut without = SetChecksum::new();
    let mut cleared = entry;
    cleared[2] = 0;
    cleared[3] = 0;
    without.add(&cleared, true);

    assert_eq!(
        with.value, without.value,
        "the checksum field was folded into its own checksum"
    );

    // On any other entry of the set both bytes are ordinary content and do count.
    let mut secondary = SetChecksum::new();
    secondary.add(&entry, false);
    let mut secondary_cleared = SetChecksum::new();
    secondary_cleared.add(&cleared, false);
    assert_ne!(secondary.value, secondary_cleared.value);
}
