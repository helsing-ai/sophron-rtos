// @relation(SPH-PORT-002, SPH-PORT-010, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The returned wait (SPH-PORT-010).

/// The result of one step of a device or function operation.
///
/// A device operation that needs a wait returns [`Step::Wait`] to its caller, and the caller waits
/// in the way that its platform permits (SPH-PORT-002). The operation does not wait itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step<T> {
    /// Call the operation again after at least this many microseconds.
    Wait {
        /// The minimum wait in microseconds.
        us: u32,
    },
    /// The operation is complete, with its value.
    Done(T),
}
