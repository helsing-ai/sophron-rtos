// @relation(SPH-KRN-087, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the bits of the task capacity and the interrupt capacity.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_task::{IrqMask, MAX_INTERRUPTS, MAX_TASKS, TaskIndex, TaskMask, irq_bit};

#[test]
fn each_record_below_the_interrupt_capacity_has_its_own_bit() {
    for index in 0..MAX_INTERRUPTS {
        assert_eq!(irq_bit(index), (1 as IrqMask) << index, "record {index}");
    }
}

#[test]
fn a_record_at_or_past_the_interrupt_capacity_has_no_bit() {
    for index in [MAX_INTERRUPTS, MAX_INTERRUPTS + 1, 255, usize::MAX] {
        assert_eq!(irq_bit(index), 0, "record {index}");
    }
}

#[test]
fn a_task_at_or_past_the_task_capacity_has_no_bit() {
    for index in 0..=u8::MAX {
        let expected = if usize::from(index) < MAX_TASKS {
            (1 as TaskMask) << index
        } else {
            0
        };
        assert_eq!(TaskIndex(index).bit(), expected, "task {index}");
    }
}
