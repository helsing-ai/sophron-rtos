// @relation(SPH-KRN-005, SPH-PROC-059, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the state accessors of the kernel core: a task outside the configuration or the capacity
//! is never read or written.

use super::*;
use crate::config::TaskConfig;
use hs_sophron_table::Band;

/// A kernel with a capacity of four tasks and a configuration of two.
fn two_of_four() -> Kernel<4> {
    let mut config = Config::<4>::EMPTY;
    config.task_count = 2;
    let task = TaskConfig {
        band: Band::Safety,
        priority: 0,
        budget_us: 1_000,
        period_us: 1_000_000,
        period_budget_us: 1_000_000,
        send_mask: 0,
        post_mask: 0,
        grants: 0,
    };
    config.tasks[0] = task;
    config.tasks[1] = TaskConfig {
        priority: 1,
        ..task
    };
    let mut kernel = Kernel::<4>::INITIAL;
    kernel.load_config(&config);
    kernel
}

fn marked() -> TaskState {
    TaskState {
        pending: 0xA5,
        ..TaskState::BOOT
    }
}

#[test]
fn a_task_of_the_configuration_is_stored_and_read_back() {
    let mut kernel = two_of_four();
    kernel.set_task(TaskIndex(1), marked());
    assert_eq!(kernel.task(TaskIndex(1)), Some(marked()));
    assert_eq!(kernel.tasks[1], marked());
}

#[test]
fn a_task_outside_the_configuration_is_not_written() {
    let mut kernel = two_of_four();
    kernel.set_task(TaskIndex(2), marked());
    assert_eq!(kernel.tasks[2], TaskState::BOOT, "inside the capacity");
    assert_eq!(kernel.task(TaskIndex(2)), None);
}

#[test]
fn a_task_outside_the_capacity_is_not_written() {
    let mut kernel = two_of_four();
    kernel.config.task_count = 200;
    kernel.set_task(TaskIndex(7), marked());
    assert!(
        kernel.tasks.iter().all(|state| *state == TaskState::BOOT),
        "no task state changes"
    );
}
