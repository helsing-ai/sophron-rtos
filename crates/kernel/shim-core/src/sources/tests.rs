// @relation(SPH-SHIM-023, SPH-SHIM-048, SPH-SHIM-049, SPH-SHIM-055, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

/// Line 28 with three sources, and line 5, which is not divided.
const RECORDS: [Record; 4] = [
    Record {
        irq: 5,
        source: None,
    },
    Record {
        irq: 64,
        source: Some((28, 0)),
    },
    Record {
        irq: 65,
        source: Some((28, 1)),
    },
    Record {
        irq: 71,
        source: Some((28, 7)),
    },
];

/// @relation(SPH-SHIM-048, scope=function, role=Verifies)
#[test]
fn each_pending_source_that_is_not_masked_gives_its_record() {
    let delivery = deliver(&RECORDS, 28, 0b1000_0011, 0, 0);
    assert_eq!(
        delivery.give, 0b1110,
        "sources 0, 1 and 7: records 1, 2 and 3"
    );
    assert_eq!(delivery.held, 0);
}

/// @relation(SPH-SHIM-048, scope=function, role=Verifies)
#[test]
fn a_source_that_no_record_names_and_another_line_give_nothing() {
    assert_eq!(
        deliver(&RECORDS, 28, 0b0100, 0, 0).give,
        0,
        "source 2 has no owner"
    );
    assert_eq!(
        deliver(&RECORDS, 29, 0b0011, 0, 0).give,
        0,
        "line 29 has no source"
    );
    assert_eq!(
        deliver(&RECORDS, 5, 0b0001, 0, 0).give,
        0,
        "line 5 is not divided"
    );
}

/// @relation(SPH-SHIM-049, scope=function, role=Verifies)
#[test]
fn a_masked_source_is_held_and_released_by_its_unmask() {
    let masked = 0b0100;
    let delivery = deliver(&RECORDS, 28, 0b0011, masked, 0);
    assert_eq!(delivery.give, 0b0010, "source 0 is given");
    assert_eq!(delivery.held, 0b0100, "source 1 is held");
    assert_eq!(released(delivery.held, masked), 0, "still masked");
    assert_eq!(released(delivery.held, 0), 0b0100, "the unmask releases it");
    // A second edge of a held source while it is masked is one held event, not two.
    let again = deliver(&RECORDS, 28, 0b0010, masked, delivery.held);
    assert_eq!(again.held, 0b0100);
    assert_eq!(again.give, 0);
}

/// @relation(SPH-SHIM-023, scope=function, role=Verifies)
#[test]
fn a_divided_line_is_enabled_while_one_source_is_not_masked() {
    assert!(
        line_enabled(&RECORDS, 28, 0b0001),
        "records 1 to 3 are not masked"
    );
    assert!(line_enabled(&RECORDS, 28, 0b0111), "record 3 is not masked");
    assert!(!line_enabled(&RECORDS, 28, 0b1110), "each source is masked");
    assert!(
        line_enabled(&RECORDS, 5, 0b1110),
        "line 5 follows its own record"
    );
    assert!(!line_enabled(&RECORDS, 5, 0b0001));
    assert!(!line_enabled(&RECORDS, 29, 0), "no record names line 29");
}

/// @relation(SPH-SHIM-055, scope=function, role=Verifies)
#[test]
fn a_clear_drops_each_held_record_of_the_task_and_keeps_the_others() {
    // Records 1 and 2 are held; the restarted task owns records 1 and 0.
    assert_eq!(held_after_clear(&RECORDS, 0, 0, 0b0011, 0b0110), 0b0100);
}

/// @relation(SPH-SHIM-055, scope=function, role=Verifies)
#[test]
fn a_clear_holds_a_source_of_another_task_that_the_read_raised() {
    // The read of line 28 raised sources 0 and 1: record 1 is of the task, record 2 is not.
    assert_eq!(held_after_clear(&RECORDS, 28, 0b0011, 0b0010, 0), 0b0100);
    // A source of the task that the read raised is dropped, not held.
    assert_eq!(held_after_clear(&RECORDS, 28, 0b0001, 0b0010, 0), 0);
}
