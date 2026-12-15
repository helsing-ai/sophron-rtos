// @relation(SPH-SUP-035, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The senders that may ask a task for a destructive test (SPH-SUP-035).
//!
//! A destructive test changes the bus or the outputs of a peripheral, for example an external
//! loopback test of a CAN controller. The manifest lists the tasks that may ask the owner of the
//! peripheral for it in `destructive_test_from`, and the build tool gives the owner the list as a
//! constant (SPH-BLD-051). The owner calls [`DestructiveTestSenders::permits`] with the sender
//! identity of the request, which the kernel gives, before it runs the test.

use crate::abi::TaskIndex;
use crate::capacity::TaskMask;

/// The tasks that may ask for a destructive test, as the start code gives them (SPH-BLD-051).
#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DestructiveTestSenders {
    mask: TaskMask,
}

impl DestructiveTestSenders {
    /// Creates the list of a task mask: bit `n` set permits task `n`. Only the generated
    /// declarations call this (SPH-BLD-051).
    #[doc(hidden)]
    pub const fn from_mask(mask: TaskMask) -> DestructiveTestSenders {
        DestructiveTestSenders { mask }
    }

    /// Tells whether `sender` may ask for a destructive test (SPH-SUP-035). An index outside the
    /// task table is not permitted.
    /// @relation(SPH-SUP-035, scope=function)
    pub fn permits(&self, sender: TaskIndex) -> bool {
        self.mask & sender.bit() != 0
    }
}

#[cfg(kani)]
mod proofs;
