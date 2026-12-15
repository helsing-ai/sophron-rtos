#![allow(
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
    clippy::cognitive_complexity,
    reason = "test code asserts each step of a ring scenario in one test"
)]

use super::*;

/// A record that does not fit is refused whole. A partial record in the file
/// would make a reader discard everything up to the next record it could parse,
/// so the recording would lie about what happened in between.
/// @relation(DEMO-REC-003, scope=function, role=Verifies)
#[test]
fn a_record_that_does_not_fit_writes_nothing() {
    let mut ring: Ring<16> = Ring::new();
    assert!(ring.push(&[b"0123456789"]));
    assert_eq!(ring.len(), 10);

    assert!(!ring.push(&[b"toolong", b"forsix"]), "13 bytes into 6 free");
    assert_eq!(ring.len(), 10, "the refused record left no trace");

    let (dropped, bytes) = ring.dropped();
    assert_eq!(dropped, 1);
    assert_eq!(bytes, 13);

    // Something that does fit still goes in.
    assert!(ring.push(&[b"abcdef"]));
    assert_eq!(ring.len(), 16);

    let mut out = [0u8; 16];
    assert_eq!(ring.read(&mut out), 16);
    assert_eq!(&out, b"0123456789abcdef");
}

/// A record given as pieces lands contiguously, which is what lets the hot path
/// write an MCAP prefix and its payload without staging them together first.
/// @relation(DEMO-REC-003, scope=function, role=Verifies)
#[test]
fn pieces_are_joined_into_one_record() {
    let mut ring: Ring<64> = Ring::new();
    assert!(ring.push(&[b"prefix:", b"payload", b"!"]));
    let mut out = [0u8; 15];
    assert_eq!(ring.read(&mut out), 15);
    assert_eq!(&out, b"prefix:payload!");
}

/// Bytes survive wrapping around the end of the buffer, in both directions —
/// a record that straddles the wrap and a read that straddles it.
/// @relation(DEMO-REC-003, scope=function, role=Verifies)
#[test]
fn records_survive_the_wrap() {
    let mut ring: Ring<10> = Ring::new();
    // Fill, drain most, so the next write starts near the end.
    assert!(ring.push(&[b"aaaaaaaa"]));
    let mut out = [0u8; 8];
    assert_eq!(ring.read(&mut out), 8);
    assert!(ring.is_empty());

    // Now head is at 8; this record wraps.
    assert!(ring.push(&[b"wrapping!"]));
    assert_eq!(ring.len(), 9);
    let mut out = [0u8; 9];
    assert_eq!(ring.read(&mut out), 9);
    assert_eq!(&out, b"wrapping!");
    assert!(ring.is_empty());
}

/// A long run of writes and drains keeps its ordering and never loses a byte,
/// which is the property the whole recording depends on.
/// @relation(DEMO-REC-003, scope=function, role=Verifies)
#[test]
fn a_long_run_preserves_every_byte_in_order() {
    let mut ring: Ring<37> = Ring::new();
    let mut expected: Vec<u8> = Vec::new();
    let mut got: Vec<u8> = Vec::new();

    for i in 0u32..2000 {
        let record = [i as u8, (i >> 8) as u8, (i >> 16) as u8];
        if ring.push(&[&record]) {
            expected.extend_from_slice(&record);
        }
        // Drain an awkward amount, so reads and writes fall out of step.
        if i % 3 == 0 {
            let mut out = [0u8; 7];
            let n = ring.read(&mut out);
            got.extend_from_slice(&out[..n]);
        }
    }
    let mut out = [0u8; 64];
    loop {
        let n = ring.read(&mut out);
        if n == 0 {
            break;
        }
        got.extend_from_slice(&out[..n]);
    }
    assert_eq!(got, expected);
}

/// The contiguous view and the byte copy agree, so a caller handing bytes
/// straight to a device sees the same stream as one copying them out.
/// @relation(DEMO-REC-003, scope=function, role=Verifies)
#[test]
fn the_contiguous_view_matches_a_copy() {
    let mut ring: Ring<8> = Ring::new();
    assert!(ring.push(&[b"abcde"]));
    let mut out = [0u8; 3];
    ring.read(&mut out);
    // head is now 3, len 2; add enough to wrap.
    assert!(ring.push(&[b"fghij"]));

    let mut via_view = Vec::new();
    while !ring.is_empty() {
        let run = ring.contiguous().to_vec();
        assert!(!run.is_empty(), "a non-empty ring always offers something");
        via_view.extend_from_slice(&run);
        ring.consume(run.len());
    }
    assert_eq!(via_view, b"defghij");
}

/// Peak occupancy is tracked, because the margin against a stalling card is
/// otherwise invisible until the day it is not enough.
/// @relation(DEMO-REC-003, scope=function, role=Verifies)
#[test]
fn peak_occupancy_is_remembered_after_draining() {
    let mut ring: Ring<100> = Ring::new();
    assert!(ring.push(&[&[0u8; 75]]));
    assert_eq!(ring.high_water_percent(), 75);

    let mut out = [0u8; 100];
    ring.read(&mut out);
    assert!(ring.is_empty());
    assert_eq!(
        ring.high_water_percent(),
        75,
        "draining does not erase the fact that it once filled"
    );

    assert!(ring.push(&[&[0u8; 90]]));
    assert_eq!(ring.high_water_percent(), 90);
}

/// An empty record is accepted and changes nothing, and a read from an empty ring
/// yields nothing rather than misbehaving.
/// @relation(DEMO-REC-003, scope=function, role=Verifies)
#[test]
fn empty_cases_are_uneventful() {
    let mut ring: Ring<8> = Ring::new();
    assert!(ring.push(&[]));
    assert!(ring.push(&[b""]));
    assert!(ring.is_empty());

    let mut out = [0u8; 4];
    assert_eq!(ring.read(&mut out), 0);
    assert_eq!(ring.contiguous().len(), 0);
    ring.consume(99); // more than is there
    assert!(ring.is_empty());
}

/// A record exactly the size of the buffer fits; one byte more does not.
/// @relation(DEMO-REC-003, scope=function, role=Verifies)
#[test]
fn the_boundary_is_where_it_should_be() {
    let mut ring: Ring<16> = Ring::new();
    assert!(!ring.push(&[&[0u8; 17]]));
    assert!(ring.push(&[&[0u8; 16]]));
    assert_eq!(ring.free(), 0);
    assert!(!ring.push(&[b"x"]));
    assert_eq!(ring.dropped().0, 2);
}
