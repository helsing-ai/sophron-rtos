// @relation(DEMO-U5-IOT-007, SPH-SUP-031, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

const PARTS: [Part; 4] = [
    Part::Imu,
    Part::Magnetometer,
    Part::Barometer,
    Part::Hygrometer,
];
const FAILURES: [Failure; 5] = [
    Failure::Configuration,
    Failure::SelfTest,
    Failure::Health,
    Failure::Bus,
    Failure::OutOfRange,
];

/// Each pair of a part and a failure has its own health word, and no word is a pass.
/// @relation(DEMO-U5-IOT-007, SPH-SUP-031, scope=function, role=Verifies)
#[test]
fn each_failure_of_each_part_has_its_own_word() {
    let mut words = [PASS; 20];
    let mut count = 0;
    for part in PARTS {
        for failure in FAILURES {
            let word = word_of(part, failure);
            assert_ne!(word, PASS);
            assert!(!words[..count].contains(&word));
            words[count] = word;
            count += 1;
        }
    }
    assert_eq!(word_of(Part::Barometer, Failure::Bus), 0x0304);
}

/// A period reports its first failure, and the next period starts as a pass.
/// @relation(DEMO-U5-IOT-007, scope=function, role=Verifies)
#[test]
fn a_period_reports_its_first_failure_then_passes_again() {
    let mut report = Report::default();
    assert_eq!(report.take(), PASS);
    report.record(Part::Magnetometer, Failure::Health);
    report.record(Part::Imu, Failure::Bus);
    assert_eq!(report.take(), word_of(Part::Magnetometer, Failure::Health));
    assert_eq!(report.take(), PASS);
}
