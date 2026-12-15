// @relation(SPH-SHIM-048, SPH-SHIM-049, SPH-SHIM-055, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Proof harnesses of the decisions for the sources of a line (HA-PANIC-EVIDENCE). The chip layer
//! gives the pending bits, and the image table gives the records, so the decisions must hold for
//! every value.

use super::{Record, deliver, held_after_clear, released};

/// The number of records of the harness. Each record is decided on its own, so a few records show
/// the rule for each.
const RECORDS: usize = 4;

fn any_record() -> Record {
    let source: Option<(u8, u8)> = if kani::any() {
        Some((kani::any(), kani::any()))
    } else {
        None
    };
    Record {
        irq: kani::any(),
        source,
    }
}

/// For every table, line, pending word, mask and held word: the delivery does not panic, gives no
/// masked record, gives each record at most once with no record held at the same time, keeps each
/// record that was held, and gives or holds only a record of a source of the line.
#[kani::proof]
#[kani::unwind(5)]
fn delivery_respects_the_masks_and_the_line() {
    let records: [Record; RECORDS] = [any_record(), any_record(), any_record(), any_record()];
    let line: u8 = kani::any();
    let pending: u32 = kani::any();
    let masked: u32 = kani::any();
    let held: u32 = kani::any();
    let delivery = deliver(&records, line, pending, masked, held);
    assert_eq!(delivery.give & masked, 0, "a masked record is never given");
    assert_eq!(
        delivery.give & delivery.held & !held,
        0,
        "a new record is given or held, not both"
    );
    assert_eq!(delivery.held & held, held, "a held record stays held");
    for (index, record) in records.iter().enumerate() {
        let bit = 1_u32 << index;
        let new = (delivery.give | delivery.held) & !held & bit != 0;
        if new {
            let Some((record_line, _)) = record.source else {
                panic!("a record without a source is never given");
            };
            assert_eq!(record_line, line, "only a source of the trapped line");
        }
    }
    assert_eq!(delivery.give >> RECORDS, 0, "no record past the table");
}

/// The unmask releases exactly the held records that the new masks do not mask.
#[kani::proof]
fn release_follows_the_masks() {
    let held: u32 = kani::any();
    let masked: u32 = kani::any();
    let out = released(held, masked);
    assert_eq!(out & masked, 0);
    assert_eq!(out | (held & masked), held);
}

/// For every table, line, pending word, owned records and held word: a clear holds no record of the
/// task, keeps each held record of another task, and holds a new record only for a source of the
/// line that the read raised (SPH-SHIM-055).
#[kani::proof]
#[kani::unwind(5)]
fn clear_holds_no_record_of_the_task_and_loses_none_of_another() {
    let records: [Record; RECORDS] = [any_record(), any_record(), any_record(), any_record()];
    let line: u8 = kani::any();
    let pending: u32 = kani::any();
    let owned: u32 = kani::any();
    let held: u32 = kani::any();
    let after = held_after_clear(&records, line, pending, owned, held);
    assert_eq!(after & owned, 0, "no record of the task stays held");
    assert_eq!(
        after & held,
        held & !owned,
        "a held record of another task stays"
    );
    let raised = deliver(&records, line, pending, u32::MAX, 0).held;
    assert_eq!(
        after & !held,
        raised & !held & !owned,
        "a new record is a raised source"
    );
}
