// @relation(SPH-SHIM-010, SPH-SHIM-048, SPH-PORT-091, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the rules of the shim core on buffers, interrupt sources and self-test lists, one
//! condition of a rule at a time.
#![allow(missing_docs, reason = "test code")]

use hs_sophron_shim_core::{
    AnnexTable, MAX_STEPS, Record, SelfTestStep, StepKind, deliver, in_regions, lists_are_valid,
};
use hs_sophron_table::{REGION_READ, RegionEntry};
use hs_sophron_task::Span;

const HOLDS: RegionEntry = RegionEntry {
    base: 0x1000,
    size: 0x100,
    attributes: REGION_READ,
};

const ELSEWHERE: RegionEntry = RegionEntry {
    base: 0x4000,
    size: 0x100,
    attributes: REGION_READ,
};

/// A region that holds the buffer grants it, and a later region that does not hold it does not
/// take the grant back (SPH-SHIM-010).
/// @relation(SPH-SHIM-010, scope=function, role=Verifies)
#[test]
fn a_later_region_does_not_take_back_the_grant_of_an_earlier_one() {
    let buffer = Span {
        addr: 0x1010,
        len: 16,
    };
    assert!(in_regions(&[HOLDS, ELSEWHERE], &buffer, REGION_READ));
    assert!(!in_regions(&[ELSEWHERE], &buffer, REGION_READ));
}

const CRC: SelfTestStep = SelfTestStep {
    kind: StepKind::ImageCrc { part_bytes: 1024 },
    part: "flash",
    technique: "CRC-32C (IEC 61508-7 A.4.4)",
    table: AnnexTable::A5,
    bound_us: 100,
};

const CHIP: SelfTestStep = SelfTestStep {
    kind: StepKind::Chip(0),
    part: "RAM ECC",
    technique: "corrected error count",
    table: AnnexTable::A6,
    bound_us: 10,
};

const ARCH: SelfTestStep = SelfTestStep {
    kind: StepKind::Arch(0),
    part: "processor registers",
    technique: "walking bit",
    table: AnnexTable::A4,
    bound_us: 10,
};

/// Each condition of a self-test list refuses the list on its own: the size, the architecture list
/// and the chip list (SPH-PORT-091).
/// @relation(SPH-PORT-091, scope=function, role=Verifies)
#[test]
fn each_rule_of_a_self_test_list_refuses_the_list_on_its_own() {
    assert!(lists_are_valid(&[ARCH], &[CRC]));
    assert!(
        !lists_are_valid(&[CHIP], &[CRC]),
        "a chip step in the architecture list"
    );
    assert!(
        !lists_are_valid(&[ARCH], &[CHIP]),
        "a chip list with no image CRC step"
    );
    let mut most = vec![CHIP; MAX_STEPS - 1];
    most.push(CRC);
    assert!(lists_are_valid(&[], &most), "the largest list");
    assert!(!lists_are_valid(&[ARCH], &most), "one step too many");
}

/// The line that the records of the source test divide.
const LINE: u8 = 28;

/// A record whose source bit is 32 or more is outside the pending word of its line, so no pending
/// bit raises it (SPH-SHIM-048).
/// @relation(SPH-SHIM-048, scope=function, role=Verifies)
#[test]
fn a_source_bit_past_the_pending_word_is_never_raised() {
    let records = [
        Record {
            irq: 64,
            source: Some((LINE, 0)),
        },
        Record {
            irq: 96,
            source: Some((LINE, 32)),
        },
    ];
    let delivery = deliver(&records, LINE, u32::MAX, 0, 0);
    assert_eq!(delivery.give, 0b01, "only the source of bit 0");
    assert_eq!(delivery.held, 0);
}
