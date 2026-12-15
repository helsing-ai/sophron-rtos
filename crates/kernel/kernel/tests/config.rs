// @relation(SPH-KRN-003, SPH-KRN-004, SPH-KRN-007, SPH-KRN-089, SPH-KRN-011, SPH-STK-001, SPH-STK-013, SPH-STK-041, SPH-KRN-082, SPH-STK-052, SPH-KRN-086, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of configuration validation and boot.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

mod support;

use hs_sophron_kernel::{Config, ConfigError, HaltReason, Kernel, Outcome, TaskConfig};
use hs_sophron_table::ParseError;
use hs_sophron_table::{Band, GRANT_FAULT_REPORT, GRANT_SELF_TEST, GRANT_TASK_STATE};
use hs_sophron_task::{MAX_INTERRUPTS, MAX_TASKS, TaskIndex};
use support::{Harness, qm, safety, table, table_with, table_with_supervisor, unclaimed};

fn halt_of(bytes: &[u8]) -> Option<HaltReason> {
    let harness = Harness::boot_table(bytes);
    let halted = harness.kernel.halt_reason();
    let safe = harness.last == Outcome::SAFE;
    assert_eq!(
        halted.is_some(),
        safe,
        "the boot outcome is safe exactly when the kernel halted"
    );
    halted
}

fn config_error(bytes: &[u8]) -> Option<ConfigError> {
    let Some(HaltReason::Config(error)) = halt_of(bytes) else {
        return None;
    };
    Some(error)
}

/// @relation(SPH-KRN-011, scope=function, role=Verifies)
#[test]
fn boot_runs_the_highest_priority_task_with_all_interrupts_masked() {
    let harness = Harness::boot(&[safety(0), safety(1), qm(2)], &[(7, 1, 1)]);
    assert_eq!(harness.running(), Some(0));
    assert_eq!(harness.last.result, None);
    assert_eq!(harness.last.masked_irqs & 1, 1);
    assert!(!harness.last.safe_state);
    assert_eq!(harness.kernel.halt_reason(), None);
}

/// @relation(SPH-KRN-003, scope=function, role=Verifies)
#[test]
fn malformed_table_halts() {
    assert_eq!(
        config_error(&[0u8; 4]),
        Some(ConfigError::Table(ParseError::TooShort))
    );
}

/// @relation(SPH-KRN-004, scope=function, role=Verifies)
#[test]
fn task_count_bounds() {
    assert_eq!(config_error(&table(&[], &[])), Some(ConfigError::TaskCount));
    let one = [safety(0)];
    assert_eq!(config_error(&table(&one, &[])), None);
    let capacity = u8::try_from(MAX_TASKS).unwrap();
    let full: Vec<_> = (0..capacity).map(safety).collect();
    assert_eq!(config_error(&table(&full, &[])), None);
    let over: Vec<_> = (0..=capacity).map(safety).collect();
    assert_eq!(
        config_error(&table(&over, &[])),
        Some(ConfigError::TaskCount)
    );
}

/// @relation(SPH-KRN-004, scope=function, role=Verifies)
#[test]
fn interrupt_count_bounds() {
    let tasks = [safety(0)];
    let capacity = u8::try_from(MAX_INTERRUPTS).unwrap();
    let full: Vec<_> = (0..capacity).map(|irq| (irq, 0, 1)).collect();
    assert_eq!(config_error(&table(&tasks, &full)), None);
    let over: Vec<_> = (0..=capacity).map(|irq| (irq, 0, 1)).collect();
    assert_eq!(
        config_error(&table(&tasks, &over)),
        Some(ConfigError::IrqCount)
    );
}

/// @relation(SPH-KRN-004, scope=function, role=Verifies)
#[test]
fn priority_other_than_the_position_halts() {
    let duplicate = table(&[safety(0), safety(0)], &[]);
    assert_eq!(config_error(&duplicate), Some(ConfigError::PriorityOrder));
    let swapped = table(&[safety(1), safety(0)], &[]);
    assert_eq!(config_error(&swapped), Some(ConfigError::PriorityOrder));
    let gap = table(&[safety(0), safety(2)], &[]);
    assert_eq!(config_error(&gap), Some(ConfigError::PriorityOrder));
}

/// @relation(SPH-KRN-004, scope=function, role=Verifies)
#[test]
fn qm_above_safety_halts() {
    let bytes = table(&[safety(0), qm(1), safety(2)], &[]);
    assert_eq!(config_error(&bytes), Some(ConfigError::BandOrder));
}

/// @relation(SPH-KRN-004, scope=function, role=Verifies)
#[test]
fn supervisor_must_be_a_safety_task_in_the_table() {
    let qm_supervisor = table_with_supervisor(&[safety(0), qm(1)], &[], 1);
    assert_eq!(config_error(&qm_supervisor), Some(ConfigError::Supervisor));
    let outside = table_with_supervisor(&[safety(0)], &[], 5);
    assert_eq!(config_error(&outside), Some(ConfigError::Supervisor));
}

/// @relation(SPH-KRN-004, scope=function, role=Verifies)
#[test]
fn zero_budget_halts() {
    let bytes = table(&[safety(0).budget(0)], &[]);
    assert_eq!(config_error(&bytes), Some(ConfigError::ZeroBudget));
}

/// @relation(SPH-KRN-004, scope=function, role=Verifies)
#[test]
fn send_only_to_a_higher_priority_task() {
    let upward = table(&[safety(0), safety(1).sends(0b01)], &[]);
    assert_eq!(config_error(&upward), None);
    let downward = table(&[safety(0).sends(0b10), safety(1)], &[]);
    assert_eq!(config_error(&downward), Some(ConfigError::SendPermission));
    let to_self = table(&[safety(0).sends(0b01)], &[]);
    assert_eq!(config_error(&to_self), Some(ConfigError::SendPermission));
    let outside = table(&[safety(0).sends(0b100)], &[]);
    assert_eq!(config_error(&outside), Some(ConfigError::SendPermission));
}

/// @relation(SPH-KRN-004, scope=function, role=Verifies)
#[test]
fn qm_may_not_post_to_safety() {
    let qm_to_safety = table(&[safety(0), qm(1).posts(0b01)], &[]);
    assert_eq!(
        config_error(&qm_to_safety),
        Some(ConfigError::PostPermission)
    );
    let safety_to_qm = table(&[safety(0).posts(0b10), qm(1)], &[]);
    assert_eq!(config_error(&safety_to_qm), None);
    let outside = table(&[safety(0).posts(0b100)], &[]);
    assert_eq!(config_error(&outside), Some(ConfigError::PostPermission));
}

/// @relation(SPH-KRN-004, scope=function, role=Verifies)
#[test]
fn interrupt_owner_and_number_are_checked() {
    let unknown_owner = table(&[safety(0)], &[(3, 1, 1)]);
    assert_eq!(config_error(&unknown_owner), Some(ConfigError::Irq));
    let duplicate = table(&[safety(0)], &[(3, 0, 1), (3, 0, 2)]);
    assert_eq!(config_error(&duplicate), Some(ConfigError::Irq));
}

/// @relation(SPH-KRN-003, scope=function, role=Verifies)
#[test]
fn kernel_reports_the_task_count_of_the_table() {
    let kernel = loaded(&table(&[safety(0), qm(1)], &[]));
    assert_eq!(kernel.task_count(), 2);
}

/// Gives the configuration that `bytes` decode to.
fn decoded(bytes: &[u8]) -> Config {
    let mut config = Config::EMPTY;
    config.decode(bytes).expect("the table decodes");
    config
}

/// Gives a kernel loaded from `bytes`.
fn loaded(bytes: &[u8]) -> Kernel {
    let mut kernel = Kernel::INITIAL;
    kernel.load(bytes);
    kernel
}

/// Gives a kernel loaded from the configuration value `config`.
fn loaded_from(config: &Config) -> Kernel {
    let mut kernel = Kernel::INITIAL;
    kernel.load_config(config);
    kernel
}

/// @relation(SPH-KRN-007, scope=function, role=Verifies)
#[test]
fn kernel_from_table_equals_kernel_from_its_configuration() {
    let bytes = table(&[safety(0), safety(1), qm(2)], &[(7, 1, 1)]);
    assert_eq!(loaded(&bytes), loaded_from(&decoded(&bytes)));
    let invalid = table(&[safety(0), safety(0)], &[]);
    assert_eq!(
        decoded(&invalid).validate(),
        Err(ConfigError::PriorityOrder)
    );
    assert_eq!(loaded(&invalid), loaded_from(&decoded(&invalid)));
}

/// A load sets the whole kernel state, so a kernel that ran loads to the same state as a kernel
/// that never ran (SPH-KRN-011, SPH-KRN-089).
/// @relation(SPH-KRN-011, SPH-KRN-089, scope=function, role=Verifies)
#[test]
fn a_load_gives_the_same_state_after_a_run() {
    let bytes = table(&[safety(0), qm(1)], &[(7, 1, 1)]);
    let mut harness = Harness::boot_table(&bytes);
    harness.kernel.load(&bytes);
    assert_eq!(harness.kernel, loaded(&bytes));
}

/// A kernel that was not loaded commands the safe state at its boot event (SPH-KRN-089).
/// @relation(SPH-KRN-089, scope=function, role=Verifies)
#[test]
fn a_kernel_that_was_not_loaded_commands_the_safe_state() {
    let mut kernel: Kernel = Kernel::INITIAL;
    assert_eq!(kernel.halt_reason(), Some(HaltReason::NotLoaded));
    let outcome = kernel.step(hs_sophron_kernel::Event {
        time_us: 0,
        kind: hs_sophron_kernel::EventKind::Boot { device_id: None },
    });
    assert_eq!(outcome, Outcome::SAFE);
}

/// A table that does not decode leaves the empty configuration (SPH-KRN-007).
/// @relation(SPH-KRN-007, scope=function, role=Verifies)
#[test]
fn a_table_that_does_not_decode_leaves_the_empty_configuration() {
    let mut config = decoded(&table(&[safety(0)], &[]));
    assert_eq!(
        config.decode(&[0u8; 4]),
        Err(ConfigError::Table(ParseError::TooShort))
    );
    assert_eq!(config, Config::EMPTY);
}

/// @relation(SPH-KRN-007, scope=function, role=Verifies)
#[test]
fn validation_applies_the_rules_to_a_configuration_value() {
    let mut config: Config = Config::EMPTY;
    assert_eq!(config.validate(), Err(ConfigError::TaskCount));
    config.task_count = 1;
    config.tasks[0] = TaskConfig {
        band: Band::Safety,
        priority: 0,
        budget_us: 100,
        period_us: 1_000_000,
        period_budget_us: 1_000_000,
        send_mask: 0,
        post_mask: 0,
        grants: 0,
    };
    assert_eq!(config.validate(), Ok(()));
    config.tasks[0].budget_us = 0;
    assert_eq!(config.validate(), Err(ConfigError::ZeroBudget));
    config.tasks[0].budget_us = 100;
    config.supervisor = TaskIndex(1);
    assert_eq!(config.validate(), Err(ConfigError::Supervisor));
    config.supervisor = TaskIndex(0);
    config.irq_count = u8::try_from(MAX_INTERRUPTS).unwrap() + 1;
    assert_eq!(config.validate(), Err(ConfigError::IrqCount));
}

/// @relation(SPH-KRN-082, scope=function, role=Verifies)
#[test]
fn a_fault_report_grant_to_a_qm_task_needs_a_debug_image_and_a_debug_kernel() {
    let specs = [safety(0), qm(1).grants(GRANT_FAULT_REPORT)];
    let release = table_with(&specs, &[], 0, false);
    assert_eq!(config_error(&release), Some(ConfigError::Grant));
    let debug = table_with(&specs, &[], 0, true);
    let expected = if cfg!(debug_assertions) {
        None
    } else {
        Some(ConfigError::Grant)
    };
    assert_eq!(config_error(&debug), expected, "a debug kernel accepts it");
    let to_safety = table(&[safety(0).grants(GRANT_FAULT_REPORT), qm(1)], &[]);
    assert_eq!(config_error(&to_safety), None);
    let state = table(&[safety(0), qm(1).grants(GRANT_TASK_STATE)], &[]);
    assert_eq!(config_error(&state), None, "any task may read the state");
}

/// @relation(SPH-KRN-004, SPH-STK-012, SPH-STK-052, scope=function, role=Verifies)
#[test]
fn an_unclaimed_task_above_a_qm_or_safety_task_halts() {
    let ordered = table(&[safety(0), qm(1), unclaimed(2)], &[]);
    assert_eq!(config_error(&ordered), None);
    let above_qm = table(&[safety(0), unclaimed(1), qm(2)], &[]);
    assert_eq!(config_error(&above_qm), Some(ConfigError::BandOrder));
    let above_safety = table(&[safety(0), unclaimed(1), safety(2)], &[]);
    assert_eq!(config_error(&above_safety), Some(ConfigError::BandOrder));
}

/// @relation(SPH-KRN-004, SPH-STK-013, SPH-STK-052, scope=function, role=Verifies)
#[test]
fn an_unclaimed_task_may_not_post_to_a_higher_band() {
    let to_qm = table(&[safety(0), qm(1), unclaimed(2).posts(0b010)], &[]);
    assert_eq!(config_error(&to_qm), Some(ConfigError::PostPermission));
    let to_safety = table(&[safety(0), qm(1), unclaimed(2).posts(0b001)], &[]);
    assert_eq!(config_error(&to_safety), Some(ConfigError::PostPermission));
    let downward = table(&[safety(0), qm(1).posts(0b100), unclaimed(2)], &[]);
    assert_eq!(config_error(&downward), None, "a higher band may post down");
    let sends_up = table(&[safety(0), qm(1), unclaimed(2).sends(0b011)], &[]);
    assert_eq!(
        config_error(&sends_up),
        None,
        "a request goes to a higher priority"
    );
}

/// @relation(SPH-KRN-004, scope=function, role=Verifies)
#[test]
fn an_unclaimed_supervisor_halts() {
    let bytes = table_with_supervisor(&[safety(0), unclaimed(1)], &[], 1);
    assert_eq!(config_error(&bytes), Some(ConfigError::Supervisor));
}

/// @relation(SPH-KRN-082, SPH-STK-052, scope=function, role=Verifies)
#[test]
fn a_fault_report_grant_to_an_unclaimed_task_halts_also_in_a_debug_image() {
    let specs = [safety(0), unclaimed(1).grants(GRANT_FAULT_REPORT)];
    let release = table_with(&specs, &[], 0, false);
    assert_eq!(config_error(&release), Some(ConfigError::Grant));
    let debug = table_with(&specs, &[], 0, true);
    assert_eq!(config_error(&debug), Some(ConfigError::Grant));
    let state = table(&[safety(0), unclaimed(1).grants(GRANT_TASK_STATE)], &[]);
    assert_eq!(config_error(&state), None, "any task may read the state");
}

/// @relation(SPH-KRN-086, scope=function, role=Verifies)
#[test]
fn a_self_test_grant_to_a_task_that_is_not_a_safety_task_halts_at_boot() {
    for debug in [false, true] {
        let to_qm = table_with(&[safety(0), qm(1).grants(GRANT_SELF_TEST)], &[], 0, debug);
        assert_eq!(
            config_error(&to_qm),
            Some(ConfigError::Grant),
            "QM, debug {debug}"
        );
        let to_unclaimed = table_with(
            &[safety(0), qm(1), unclaimed(2).grants(GRANT_SELF_TEST)],
            &[],
            0,
            debug,
        );
        assert_eq!(
            config_error(&to_unclaimed),
            Some(ConfigError::Grant),
            "unclaimed, debug {debug}"
        );
    }
    let to_safety = table(&[safety(0), safety(1).grants(GRANT_SELF_TEST), qm(2)], &[]);
    assert_eq!(config_error(&to_safety), None, "a safety task may have it");
}
