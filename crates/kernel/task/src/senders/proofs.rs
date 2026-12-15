// @relation(SPH-SUP-035, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Proof harness of the sender check of a destructive test (HA-PANIC-EVIDENCE).

use super::DestructiveTestSenders;
use crate::abi::TaskIndex;
use crate::capacity::{MAX_TASKS, TaskMask};

/// For every list and sender, `permits` does not panic, and it permits a sender exactly when the
/// sender is inside the task table and its bit is set in the list (SPH-SUP-035).
/// @relation(SPH-SUP-035, scope=function, role=Verifies)
#[kani::proof]
fn permits_exactly_the_listed_senders() {
    let mask: TaskMask = kani::any();
    let index: u8 = kani::any();
    let permitted = DestructiveTestSenders::from_mask(mask).permits(TaskIndex(index));
    let listed = usize::from(index) < MAX_TASKS && (mask >> index) & 1 == 1;
    assert_eq!(permitted, listed);
}
