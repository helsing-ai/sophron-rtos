// @relation(SPH-SHIM-063, SPH-SHIM-064, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the decisions for the fault interrupts of the chip layer.

use super::*;

const FAULTS: [u8; 2] = [11, 152];

fn line(irq: u8) -> Record {
    Record { irq, source: None }
}

/// @relation(SPH-SHIM-064, scope=function, role=Verifies)
#[test]
fn only_a_listed_interrupt_is_a_fault_interrupt() {
    assert!(is_fault_irq(&FAULTS, 11));
    assert!(is_fault_irq(&FAULTS, 152));
    for irq in [0, 10, 12, 151, 153, 255] {
        assert!(!is_fault_irq(&FAULTS, irq), "{irq}");
    }
    assert!(!is_fault_irq(&[], 0), "a chip with no fault interrupt");
}

/// @relation(SPH-SHIM-063, scope=function, role=Verifies)
#[test]
fn a_record_or_the_alarm_on_a_fault_interrupt_is_refused() {
    assert!(faults_are_free(&FAULTS, 28, &[line(5), line(37)]));
    assert!(!faults_are_free(&FAULTS, 11, &[line(5)]), "the alarm");
    assert!(
        !faults_are_free(&FAULTS, 28, &[line(5), line(152)]),
        "a record"
    );
    let source_on_fault = Record {
        irq: 64,
        source: Some((11, 0)),
    };
    assert!(
        !faults_are_free(&FAULTS, 28, &[source_on_fault]),
        "the line of a source"
    );
    let source_elsewhere = Record {
        irq: 64,
        source: Some((12, 0)),
    };
    assert!(faults_are_free(&FAULTS, 28, &[source_elsewhere]));
    assert!(faults_are_free(&[], 11, &[line(11)]), "no fault interrupt");
}
