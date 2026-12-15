// @relation(SPH-BLD-042, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

fn encoded(entries: &[(&str, u32, u32)]) -> Vec<u8> {
    let mut buffer = vec![0u8; dma_len(entries.len())];
    let length = encode_dma(entries, &mut buffer).expect("the list encodes");
    assert_eq!(length, buffer.len());
    buffer
}

/// @relation(SPH-BLD-042, scope=function, role=Verifies)
#[test]
fn a_list_encodes_in_the_documented_layout() {
    let bytes = encoded(&[("eth", 0x2040_0000, 0x4000), ("edma", 0x2040_8000, 0x20)]);
    let mut expected = Vec::new();
    expected.extend_from_slice(b"SPHD");
    expected.extend_from_slice(&[1, 0, 2, 0]);
    expected.extend_from_slice(b"eth\0\0\0\0\0\0\0\0\0\0\0\0\0");
    expected.extend_from_slice(&[0x00, 0x00, 0x40, 0x20, 0x00, 0x40, 0x00, 0x00]);
    expected.extend_from_slice(b"edma\0\0\0\0\0\0\0\0\0\0\0\0");
    expected.extend_from_slice(&[0x00, 0x80, 0x40, 0x20, 0x20, 0x00, 0x00, 0x00]);
    assert_eq!(bytes, expected);
}

/// @relation(SPH-BLD-042, scope=function, role=Verifies)
#[test]
fn each_entry_reads_back_as_it_was_written() {
    let entries = [("eth", 0x2040_0000, 0x4000), ("sixteen_bytes_ok", 7, 9)];
    let bytes = encoded(&entries);
    assert_eq!(dma_count(&bytes), Some(2));
    for (index, (master, base, size)) in entries.iter().enumerate() {
        let entry = dma_entry(&bytes, index).expect("an entry");
        assert_eq!(entry.master, master.as_bytes());
        assert_eq!((entry.base, entry.size), (*base, *size));
    }
    assert_eq!(dma_entry(&bytes, 2), None);
    let empty = encoded(&[]);
    assert_eq!(empty, b"SPHD\x01\x00\x00\x00");
    assert_eq!(dma_count(&empty), Some(0));
    assert_eq!(dma_entry(&empty, 0), None);
}

/// @relation(SPH-BLD-042, scope=function, role=Verifies)
#[test]
fn a_name_that_the_field_cannot_hold_is_refused() {
    let mut buffer = [0u8; 64];
    for master in ["", "seventeen_bytes__", "with space", "caf\u{e9}"] {
        assert_eq!(
            encode_dma(&[(master, 0, 0)], &mut buffer),
            Err(DmaEncodeError::BadMaster),
            "{master:?}"
        );
    }
    assert_eq!(
        encode_dma(&[("eth", 0, 0)], &mut buffer[..31]),
        Err(DmaEncodeError::BufferTooShort)
    );
}

/// @relation(SPH-BLD-042, scope=function, role=Verifies)
#[test]
fn a_malformed_list_has_no_count_and_no_entry() {
    let good = encoded(&[("eth", 1, 2)]);
    let mut magic = good.clone();
    magic[0] = b'X';
    let mut version = good.clone();
    version[4] = 2;
    let mut count = good.clone();
    count[6] = 2;
    let short = &good[..good.len() - 1];
    let mut long = good.clone();
    long.push(0);
    for bytes in [&magic[..], &version, &count, short, &long, &good[..7], &[]] {
        assert_eq!(dma_count(bytes), None, "{bytes:?}");
        assert_eq!(dma_entry(bytes, 0), None);
    }
}

/// @relation(SPH-BLD-042, scope=function, role=Verifies)
#[test]
fn a_name_that_is_not_padded_with_zero_bytes_has_no_entry() {
    let good = encoded(&[("eth", 1, 2)]);
    let mut gap = good.clone();
    gap[8 + 5] = b'x';
    let mut empty = good.clone();
    empty[8] = 0;
    let mut control = good;
    control[8 + 1] = 0x07;
    for bytes in [gap, empty, control] {
        assert_eq!(dma_count(&bytes), Some(1));
        assert_eq!(dma_entry(&bytes, 0), None, "{bytes:?}");
    }
}

/// @relation(SPH-BLD-042, scope=function, role=Verifies)
#[test]
fn a_full_name_of_sixteen_bytes_needs_no_padding() {
    let bytes = encoded(&[("abcdefghijklmnop", 1, 2)]);
    let entry = dma_entry(&bytes, 0).expect("an entry");
    assert_eq!(entry.master, b"abcdefghijklmnop");
}
