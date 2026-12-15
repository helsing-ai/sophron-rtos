// @relation(SPH-LIB-CMD-002, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Proof harnesses of the check (HA-PANIC-EVIDENCE). Another core can write each word of a command
//! record, so the check must hold for every record and every set of limits.

use super::{CODE_RESTART, Command, CommandRecord, Limits, check, check_word};

/// For every record and limits: the check does not panic; an accepted record has the check word of
/// its fields; an accepted task argument names a task of the safety core; and an accepted restart
/// names a restartable task.
#[kani::proof]
fn the_check_accepts_only_the_closed_set() {
    let record = CommandRecord {
        sequence: kani::any(),
        code: kani::any(),
        argument: kani::any(),
        check: kani::any(),
    };
    let limits = Limits {
        task_count: kani::any(),
        restartable: kani::any(),
    };
    let Ok(command) = check(&record, &limits) else {
        return;
    };
    assert_eq!(
        record.check,
        check_word(record.sequence, record.code, record.argument)
    );
    if let Command::TaskState(task) = command {
        assert!(task < limits.task_count);
        assert_eq!(u32::from(task), record.argument);
    }
    if let Command::Restart(task) = command {
        assert_eq!(record.code, CODE_RESTART);
        assert!(task < limits.task_count);
        assert_ne!(limits.restartable & (1 << task), 0);
    }
}
