// @relation(DEMO-U5-IOT-007, SPH-LIB-DEV-055, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

/// An edge of the line always gives a read.
/// @relation(DEMO-U5-IOT-007, scope=function, role=Verifies)
#[test]
fn an_edge_gives_a_read() {
    let mut pace = Pace::new(10_000, 0);
    assert!(pace.due(true, 1));
    assert!(pace.due(true, 2));
}

/// With no edge, the part is read when two sample periods passed since the last read, and not
/// before, so a held data-ready level does not stop the reads.
/// @relation(DEMO-U5-IOT-007, SPH-LIB-DEV-055, scope=function, role=Verifies)
#[test]
fn a_quiet_line_gives_a_read_after_two_periods() {
    let mut pace = Pace::new(10_000, 1_000);
    assert!(!pace.due(false, 20_999));
    assert!(pace.due(false, 21_000));
    assert!(!pace.due(false, 40_999));
    assert!(pace.due(false, 41_000));
}

/// A read on an edge starts the two periods again.
/// @relation(DEMO-U5-IOT-007, scope=function, role=Verifies)
#[test]
fn an_edge_starts_the_quiet_time_again() {
    let mut pace = Pace::new(10_000, 0);
    assert!(pace.due(true, 15_000));
    assert!(!pace.due(false, 30_000));
    assert!(pace.due(false, 35_000));
}
