// @relation(SPH-BLD-050, SPH-BLD-051, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The built-in test keys of the manifest: the health task and the health policy of each task
//! (SPH-BLD-050), and the senders of a destructive test (SPH-BLD-051). The rules and the constants
//! are functions of the parsed manifest only.

use crate::manifest::{Band, HealthPolicy, Manifest, Task};
use std::fmt::Write as _;

/// Gives one message for each defect of the built-in test keys (SPH-BLD-050, SPH-BLD-051).
pub fn check(manifest: &Manifest) -> Vec<String> {
    let mut errors = Vec::new();
    check_health(manifest, &mut errors);
    for task in &manifest.tasks {
        check_senders(manifest, task, &mut errors);
    }
    errors
}

/// The health task is a safety task of the manifest; each task with a policy may send to it; and
/// it has the fault report when a task has the policy `fault` (SPH-BLD-050).
fn check_health(manifest: &Manifest, errors: &mut Vec<String>) {
    let Some(name) = &manifest.health else {
        for task in &manifest.tasks {
            if task.health.is_some() {
                errors.push(format!(
                    "task `{}` gives a health policy and the manifest names no health task",
                    task.name
                ));
            }
        }
        return;
    };
    let Some(health) = manifest.task(name) else {
        errors.push(format!("the health task `{name}` is not a task"));
        return;
    };
    if health.band != Band::Safety {
        errors.push(format!("the health task `{name}` is not a safety task"));
    }
    let fault_report = health.grant_bits(false) & hs_sophron_table::GRANT_FAULT_REPORT != 0;
    for task in &manifest.tasks {
        let Some(policy) = task.health else {
            continue;
        };
        if !task.sends_to.contains(name) {
            errors.push(format!(
                "task `{}` has a health policy and may not send to health task `{name}`",
                task.name
            ));
        }
        if policy == HealthPolicy::Fault && !fault_report {
            errors.push(format!(
                "task `{}` has the health policy `fault` and health task `{name}` does not have the fault report",
                task.name
            ));
        }
    }
}

/// Each sender of a destructive test of `owner` is a task that may send to the owner, and is not a
/// QM or an unclaimed task when the owner is a safety task (SPH-BLD-051).
fn check_senders(manifest: &Manifest, owner: &Task, errors: &mut Vec<String>) {
    for name in &owner.destructive_test_from {
        let Some(sender) = manifest.task(name) else {
            errors.push(format!(
                "task `{}` lists unknown task `{name}` in `destructive_test_from`",
                owner.name
            ));
            continue;
        };
        if owner.band == Band::Safety && sender.band != Band::Safety {
            errors.push(format!(
                "safety task `{}` lists {} task `{name}` in `destructive_test_from`",
                owner.name,
                sender.band.label()
            ));
        }
        if !sender.sends_to.contains(&owner.name) {
            errors.push(format!(
                "task `{name}` in `destructive_test_from` of `{}` may not send to it",
                owner.name
            ));
        }
    }
}

/// Gives the task mask of the tasks that `names` lists, with the task indices of `manifest`.
fn mask_of(manifest: &Manifest, names: &[String]) -> hs_sophron_task::TaskMask {
    let mut mask: hs_sophron_task::TaskMask = 0;
    for name in names {
        let Some(index) = manifest.task_index(name) else {
            continue;
        };
        let one: hs_sophron_task::TaskMask = 1;
        let Some(bit) = one.checked_shl(u32::try_from(index).unwrap_or(u32::MAX)) else {
            continue;
        };
        mask |= bit;
    }
    mask
}

/// Gives the task mask of the tasks with the health policy `policy`.
fn policy_mask(manifest: &Manifest, policy: HealthPolicy) -> hs_sophron_task::TaskMask {
    let mut names = Vec::new();
    for task in &manifest.tasks {
        if task.health == Some(policy) {
            names.push(task.name.clone());
        }
    }
    mask_of(manifest, &names)
}

/// Writes the health policy of each task for the health task when the manifest names one
/// (SPH-BLD-050), and the senders of a destructive test of each task that lists them (SPH-BLD-051).
pub fn write_constants(manifest: &Manifest, out: &mut String) {
    if manifest.health.is_some() {
        let fault = policy_mask(manifest, HealthPolicy::Fault);
        let record = policy_mask(manifest, HealthPolicy::Record);
        let _ = writeln!(
            out,
            "    /// Bit `n` set: task `n` has the health policy `fault` (SPH-BLD-050).\n    pub const HEALTH_FAULT_TASKS: hs_sophron_task::TaskMask = 0b{fault:b};\n    /// Bit `n` set: task `n` has the health policy `record` (SPH-BLD-050).\n    pub const HEALTH_RECORD_TASKS: hs_sophron_task::TaskMask = 0b{record:b};"
        );
    }
    for task in &manifest.tasks {
        if task.destructive_test_from.is_empty() {
            continue;
        }
        let mask = mask_of(manifest, &task.destructive_test_from);
        let _ = writeln!(
            out,
            "    /// The tasks that may ask task `{}` for a destructive test (SPH-BLD-051).\n    pub const DESTRUCTIVE_TEST_FROM_{}: hs_sophron_task::DestructiveTestSenders = hs_sophron_task::DestructiveTestSenders::from_mask(0b{mask:b});",
            task.name,
            task.name.to_ascii_uppercase()
        );
    }
}
