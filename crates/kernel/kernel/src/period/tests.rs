// @relation(SPH-KRN-052, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the period arithmetic.

use super::*;

#[test]
fn the_current_period_is_a_whole_number_of_periods_after_the_first() {
    assert_eq!(current_start(0, 10_000, 0), 0);
    assert_eq!(current_start(0, 10_000, 9_999), 0);
    assert_eq!(current_start(0, 10_000, 10_000), 10_000);
    assert_eq!(
        current_start(0, 10_000, 35_000),
        30_000,
        "periods do not move when a task waits"
    );
    assert_eq!(
        current_start(20_000, 10_000, 15_000),
        20_000,
        "never before the current start"
    );
    assert_eq!(current_start(5, 0, 100), 5, "a zero period does not divide");
    assert_eq!(
        current_start(0, 7, u64::MAX),
        u64::MAX - u64::MAX % 7,
        "no overflow"
    );
}
