// @relation(DEMO-REC-002, DEMO-REC-004, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

fn name(session: u32) -> heapless_name::Name {
    heapless_name::Name::new(session)
}

/// A tiny owned wrapper so tests can compare names without an allocator's help
/// being the thing under test.
mod heapless_name {
    use super::super::{format_name, NAME_LEN};

    pub struct Name(pub [u8; NAME_LEN]);

    impl Name {
        pub fn new(session: u32) -> Self {
            let mut buf = [0u8; NAME_LEN];
            format_name(session, &mut buf);
            Self(buf)
        }
        pub fn as_str(&self) -> &str {
            core::str::from_utf8(&self.0).unwrap()
        }
    }
}

fn scan_of(names: &[&str]) -> Scan {
    let mut scan = Scan::new();
    for n in names {
        scan.observe(n);
    }
    scan
}

/// Names are zero-padded so a directory listing reads in flight order, and every
/// name round-trips back to its number.
/// @relation(DEMO-REC-004, scope=function, role=Verifies)
#[test]
fn names_are_padded_and_round_trip() {
    assert_eq!(name(1).as_str(), "00000001.mcap");
    assert_eq!(name(42).as_str(), "00000042.mcap");
    assert_eq!(name(MAX_SESSION).as_str(), "99999999.mcap");

    for n in [0, 1, 9, 10, 4242, 12_345_678, MAX_SESSION] {
        assert_eq!(parse_name(name(n).as_str()), Some(n), "round trip of {n}");
    }

    // Lexical order matches numeric order, which is the point of the padding.
    assert!(name(9).as_str() < name(10).as_str());
    assert!(name(99).as_str() < name(100).as_str());
}

/// An empty card starts at one, so a card with any recording on it has a
/// non-zero newest.
/// @relation(DEMO-REC-004, scope=function, role=Verifies)
#[test]
fn an_empty_card_starts_at_one() {
    let scan = Scan::new();
    assert_eq!(scan.next_session(), 1);
    assert_eq!(scan.oldest(), None);
    assert_eq!(scan.sessions(), 0);
}

/// The next session is one past the highest present, never a gap.
///
/// A gap means a recording was pulled or reclaimed. Filling it would give two
/// recordings the same name, and the whole point of the numbering is that a later
/// session is never confused with an earlier one.
/// @relation(DEMO-REC-004, scope=function, role=Verifies)
#[test]
fn gaps_are_not_reused() {
    let scan = scan_of(&["00000001.mcap", "00000007.mcap", "00000003.mcap"]);
    assert_eq!(scan.next_session(), 8);
    assert_eq!(scan.oldest(), Some(1));
    assert_eq!(scan.newest(), Some(7));
    assert_eq!(scan.sessions(), 3);
}

/// Reclaiming takes the lowest number present, which is the oldest recording, and
/// keeps taking the next lowest as they go.
/// @relation(DEMO-REC-002, scope=function, role=Verifies)
#[test]
fn reclaim_takes_the_oldest_first() {
    let mut present = alloc_vec(&["00000004.mcap", "00000002.mcap", "00000009.mcap"]);
    let mut taken = Vec::new();
    while present.len() > 1 {
        let scan = scan_of(&present.iter().map(|s| s.as_str()).collect::<Vec<_>>());
        let oldest = scan.oldest().expect("something is present");
        taken.push(oldest);
        let victim = name(oldest);
        present.retain(|s| s != victim.as_str());
    }
    assert_eq!(taken, [2, 4], "oldest first, and the newest is never taken");
}

fn alloc_vec(names: &[&str]) -> Vec<String> {
    names.iter().map(|s| (*s).to_owned()).collect()
}

/// Files that are not recordings are counted but otherwise ignored: they must not
/// shift the numbering and must never be chosen for deletion. A card is a
/// filesystem and someone will drop a file on it.
/// @relation(DEMO-REC-004, scope=function, role=Verifies)
#[test]
fn strangers_are_counted_but_never_numbered_or_deleted() {
    let scan = scan_of(&[
        "00000005.mcap",
        "notes.txt",
        "99999999.txt",
        "0000000A.mcap",
        "0000001.mcap",
        "000000012.mcap",
        "System Volume Information",
        ".Spotlight-V100",
        "00000005.MCAP.bak",
    ]);
    assert_eq!(scan.sessions(), 1);
    assert_eq!(scan.strangers(), 8);
    assert_eq!(scan.next_session(), 6);
    assert_eq!(
        scan.oldest(),
        Some(5),
        "only a real recording can be reclaimed"
    );
}

/// A filesystem that hands names back upper-cased still yields its recordings —
/// exFAT folds case, so the same file can be presented either way.
/// @relation(DEMO-REC-004, scope=function, role=Verifies)
#[test]
fn the_extension_is_matched_case_insensitively() {
    assert_eq!(parse_name("00000012.MCAP"), Some(12));
    assert_eq!(parse_name("00000012.McAp"), Some(12));
    let scan = scan_of(&["00000012.MCAP"]);
    assert_eq!(scan.sessions(), 1);
    assert_eq!(scan.next_session(), 13);
}

/// Non-ASCII input cannot panic the parser or be mistaken for a session. Names
/// come off a card that anything may have written, so they are untrusted input
/// (SPH-LIB-EXFAT-005).
/// @relation(DEMO-REC-004, scope=function, role=Verifies)
#[test]
fn non_ascii_names_are_rejected_without_panicking() {
    for bad in [
        "",
        ".mcap",
        "00000001.mcap ",
        " 00000001.mcap",
        "0000000\u{00e9}.mcap",
        "\u{1F4BE}\u{1F4BE}.mcap",
        "\u{00e9}\u{00e9}\u{00e9}\u{00e9}.mcap",
    ] {
        assert_eq!(parse_name(bad), None, "{bad:?} is not a session name");
    }
}

/// The end of the numbering is reported rather than silently wrapping into a name
/// already in use.
/// @relation(DEMO-REC-004, scope=function, role=Verifies)
#[test]
fn exhaustion_is_reported_rather_than_wrapping() {
    let scan = scan_of(&["99999999.mcap"]);
    assert!(scan.exhausted());
    assert_eq!(
        scan.next_session(),
        MAX_SESSION,
        "clamped rather than wrapped to 0, which would collide with a low-numbered file"
    );

    let scan = scan_of(&["00000001.mcap"]);
    assert!(!scan.exhausted());
}
