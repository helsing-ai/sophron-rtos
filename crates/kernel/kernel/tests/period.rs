// @relation(SPH-KRN-052, SPH-KRN-053, SPH-KRN-054, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the period budget: accounting, the wait at the period budget, and the configuration.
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

use hs_sophron_kernel::{ConfigError, HaltReason};
use hs_sophron_task::{FaultKind, Syscall};
use support::{Harness, qm, safety, table, task};

fn config_error(bytes: &[u8]) -> Option<ConfigError> {
    let harness = Harness::boot_table(bytes);
    let Some(HaltReason::Config(error)) = harness.kernel.halt_reason() else {
        return None;
    };
    Some(error)
}

/// A supervisor that waits, a QM task 1 with a budget of 500 µs, a period of 10 ms and a period
/// budget of 2 ms, and a QM task 2 below it that may post to task 1 and has a large budget.
fn system() -> Harness {
    let mut harness = Harness::boot(
        &[
            safety(0),
            qm(1).budget(500).period(10_000, 2_000),
            qm(2)
                .budget(100_000)
                .period(1_000_000, 1_000_000)
                .posts(0b010),
        ],
        &[],
    );
    harness.block();
    assert_eq!(harness.running(), Some(1));
    harness
}

/// Lets task 1 run for `us` microseconds of one activation and then wait for a notification bit
/// that task 2 never posts. Task 2 runs while task 1 waits.
fn activation(harness: &mut Harness, us: u64) {
    assert_eq!(harness.running(), Some(1));
    harness.event(
        us,
        hs_sophron_kernel::EventKind::Syscall {
            task: task(1),
            call: Syscall::Recv {
                mask: 1,
                accept_requests: false,
            },
        },
    );
}

/// @relation(SPH-KRN-052, SPH-KRN-053, scope=function, role=Verifies)
#[test]
fn a_task_at_its_period_budget_waits_for_its_next_period_without_a_fault() {
    let mut harness = system();
    // Four activations of 400 µs each use 1600 µs.
    wake(&mut harness);
    // The fifth activation reaches the period budget after 400 µs, before its own budget.
    let period_alarm = harness.time_us + 400;
    assert_eq!(
        harness.last.alarm_us,
        Some(period_alarm),
        "the alarm is the period budget"
    );
    let outcome = harness.alarm();
    assert_eq!(
        outcome.run,
        Some(task(2)),
        "task 1 waits; task 2 keeps the processor"
    );
    assert_eq!(harness.kernel.halt_reason(), None);
    assert_ne!(
        outcome.run,
        Some(task(0)),
        "no fault notification wakes the supervisor"
    );
    assert_eq!(
        outcome.alarm_us,
        Some(10_000),
        "the alarm is the start of the next period of task 1"
    );
    let resumed = harness.alarm();
    assert_eq!(
        resumed.run,
        Some(task(1)),
        "task 1 continues in its next period"
    );
    assert_eq!(resumed.result, None, "it continues where it stopped");
}

/// @relation(SPH-KRN-052, scope=function, role=Verifies)
#[test]
fn the_period_use_starts_again_at_each_period() {
    let mut harness = system();
    for _ in 0..3 {
        activation(&mut harness, 400);
        harness.call(Syscall::Post {
            to: task(1),
            bits: 1,
        });
    }
    activation(&mut harness, 400);
    assert_eq!(harness.running(), Some(2));
    let advance = 10_000 - harness.time_us + 5;
    harness.event(
        advance,
        hs_sophron_kernel::EventKind::Syscall {
            task: task(2),
            call: Syscall::Post {
                to: task(1),
                bits: 1,
            },
        },
    );
    assert_eq!(harness.running(), Some(1));
    let budget_alarm = harness.time_us + 501;
    assert_eq!(
        harness.last.alarm_us,
        Some(budget_alarm),
        "in the new period the 1600 µs of the old one are gone, so the activation budget is first"
    );
}

/// Runs four activations of 400 µs of task 1, and lets task 2 wake it after each one.
fn wake(harness: &mut Harness) {
    for _ in 0..4 {
        activation(harness, 400);
        harness.call(Syscall::Post {
            to: task(1),
            bits: 1,
        });
    }
    assert_eq!(harness.running(), Some(1));
}

/// @relation(SPH-KRN-052, scope=function, role=Verifies)
#[test]
fn a_restart_keeps_the_period_use() {
    let mut harness = system();
    wake(&mut harness);
    harness.event(
        100,
        hs_sophron_kernel::EventKind::Fault {
            task: task(1),
            kind: FaultKind::Panic,
        },
    );
    assert_eq!(harness.running(), Some(0), "the supervisor takes the fault");
    harness.call(Syscall::Restart { task: task(1) });
    harness.block();
    assert_eq!(
        harness.running(),
        Some(1),
        "task 1 runs again after its restart"
    );
    let period_alarm = harness.time_us + (2_000 - 1_700);
    assert_eq!(
        harness.last.alarm_us,
        Some(period_alarm),
        "the restart did not give back the 1700 µs that task 1 used in this period"
    );
}

/// @relation(SPH-KRN-054, scope=function, role=Verifies)
#[test]
fn each_period_budget_rule_refuses_the_configuration() {
    let cases = [
        (qm(1).period(0, 0), ConfigError::Period),
        (qm(1).period(10_000, 0), ConfigError::Period),
        (qm(1).period(10_000, 20_000), ConfigError::Period),
        (
            qm(1).budget(3_000).period(10_000, 2_000),
            ConfigError::Period,
        ),
    ];
    for (spec, error) in cases {
        let bytes = table(&[safety(0), spec], &[]);
        assert_eq!(
            config_error(&bytes),
            Some(error),
            "{:?}",
            (spec.period_us, spec.period_budget_us)
        );
    }
    let valid = table(&[safety(0), qm(1).budget(2_000).period(10_000, 2_000)], &[]);
    assert_eq!(
        config_error(&valid),
        None,
        "a budget equal to the period budget is valid"
    );
}
