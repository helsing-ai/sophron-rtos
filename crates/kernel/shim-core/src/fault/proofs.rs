// @relation(SPH-SHIM-063, SPH-SHIM-064, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Proof harnesses of the decisions for the fault interrupts (HA-PANIC-EVIDENCE). The chip layer
//! gives the list and the image table gives the records, so the decisions must hold for every value.

use super::{faults_are_free, is_fault_irq};
use crate::sources::Record;

/// The number of fault interrupts and of records of the harness.
const FAULTS: usize = 3;
const RECORDS: usize = 3;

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

/// For every list of fault interrupts, alarm and records: when the boot accepts them, no record, no
/// line of a source and not the alarm is a fault interrupt, so a trap of a fault interrupt never
/// reaches the kernel core and a trap of a record never reaches the chip layer; and an interrupt is a
/// fault interrupt exactly when the list holds it (SPH-SHIM-063, SPH-SHIM-064).
/// @relation(SPH-SHIM-063, SPH-SHIM-064, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(5)]
fn a_fault_interrupt_never_reaches_the_kernel_core() {
    let faults: [u8; FAULTS] = kani::any();
    let records: [Record; RECORDS] = [any_record(), any_record(), any_record()];
    let alarm: u8 = kani::any();
    let irq: u8 = kani::any();
    let listed = faults[0] == irq || faults[1] == irq || faults[2] == irq;
    assert_eq!(is_fault_irq(&faults, irq), listed);
    if faults_are_free(&faults, alarm, &records) {
        assert!(!is_fault_irq(&faults, alarm));
        for record in records {
            assert!(!is_fault_irq(&faults, record.irq));
            if let Some((line, _)) = record.source {
                assert!(!is_fault_irq(&faults, line));
            }
        }
    }
}
