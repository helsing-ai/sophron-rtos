// @relation(DEMO-U5-IOT-007, SPH-LIB-DEV-062, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

#[derive(Debug)]
enum DriverError {
    Saturated,
    OutOfRange,
    Bus,
    ConfigurationLost,
}

fn kind_of(error: &DriverError) -> ErrorKind {
    match error {
        DriverError::Saturated => ErrorKind::Saturated,
        DriverError::OutOfRange => ErrorKind::OutOfRange,
        DriverError::Bus => ErrorKind::Bus,
        DriverError::ConfigurationLost => ErrorKind::Other,
    }
}

/// A sample and an empty read pass through; a saturation is its own outcome and not a failure; each
/// other error is the failure of its kind.
/// @relation(DEMO-U5-IOT-007, SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn a_saturation_is_not_a_failure_and_each_error_has_its_failure() {
    assert_eq!(outcome_of(Ok(Some(5)), kind_of), Outcome::Sample(5));
    assert_eq!(outcome_of::<u8, _>(Ok(None), kind_of), Outcome::Empty);
    let cases = [
        (DriverError::Saturated, Outcome::Saturated),
        (
            DriverError::OutOfRange,
            Outcome::Failed(Failure::OutOfRange),
        ),
        (DriverError::Bus, Outcome::Failed(Failure::Bus)),
        (
            DriverError::ConfigurationLost,
            Outcome::Failed(Failure::Health),
        ),
    ];
    for (error, expected) in cases {
        assert_eq!(outcome_of::<u8, _>(Err(error), kind_of), expected);
    }
}
