// @relation(SPH-SHIM-010, SPH-SHIM-026, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the buffer check.
#![allow(missing_docs, reason = "test code")]

use hs_sophron_shim_core::{contains, in_regions};
use hs_sophron_table::{REGION_READ, REGION_SHARED, REGION_WRITE, RegionEntry};
use hs_sophron_task::Span;

const REGION: RegionEntry = RegionEntry {
    base: 0x1000,
    size: 0x100,
    attributes: REGION_READ,
};

/// @relation(SPH-SHIM-010, scope=function, role=Verifies)
#[test]
fn region_holds_a_buffer_only_when_every_byte_is_inside() {
    assert!(contains(
        &REGION,
        &Span {
            addr: 0x1000,
            len: 0x100
        }
    ));
    assert!(
        !contains(
            &REGION,
            &Span {
                addr: 0x1001,
                len: 0x100
            }
        ),
        "one byte past the end"
    );
    assert!(
        !contains(
            &REGION,
            &Span {
                addr: 0xFFF,
                len: 2
            }
        ),
        "one byte before the start"
    );
    assert!(
        contains(&REGION, &Span { addr: 0, len: 0 }),
        "an empty buffer"
    );
}

/// @relation(SPH-SHIM-010, scope=function, role=Verifies)
#[test]
fn wrapping_ranges_hold_nothing() {
    assert!(!contains(
        &REGION,
        &Span {
            addr: u32::MAX,
            len: 2
        }
    ));
    let wrapping = RegionEntry {
        base: u32::MAX - 0xF,
        size: 0x100,
        attributes: REGION_READ,
    };
    assert!(!contains(
        &wrapping,
        &Span {
            addr: u32::MAX - 0xF,
            len: 1
        }
    ));
}

/// @relation(SPH-SHIM-010, scope=function, role=Verifies)
#[test]
fn access_must_match_the_region_attributes() {
    let buffer = Span {
        addr: 0x1010,
        len: 4,
    };
    assert!(in_regions(&[REGION], &buffer, REGION_READ));
    assert!(!in_regions(&[REGION], &buffer, REGION_WRITE));
    assert!(in_regions(&[], &Span::EMPTY, REGION_WRITE));
}

/// @relation(SPH-SHIM-026, scope=function, role=Verifies)
#[test]
fn a_buffer_in_a_shared_region_is_outside_the_task() {
    let shared = RegionEntry {
        base: 0x2000,
        size: 0x100,
        attributes: REGION_READ | REGION_WRITE | REGION_SHARED,
    };
    let buffer = Span {
        addr: 0x2010,
        len: 16,
    };
    assert!(contains(&shared, &buffer), "the region holds the bytes");
    assert!(
        !in_regions(&[shared], &buffer, REGION_READ),
        "but no request is read from it"
    );
    assert!(
        !in_regions(&[shared], &buffer, REGION_WRITE),
        "and no reply is written into it"
    );
    let both = [shared, REGION];
    let elsewhere = Span {
        addr: 0x1010,
        len: 16,
    };
    assert!(
        in_regions(&both, &elsewhere, REGION_READ),
        "another region still serves"
    );
}
