// @relation(SPH-PORT-093, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The entry of a task (SPH-PORT-093).

use crate::start::Start;
use crate::sys::Sys;
use crate::timer::Timer;

/// The entry of a task in Rust. The manifest key `entry` names a type that implements this trait,
/// and the start code calls [`Task::run`] through it (SPH-BLD-047), so a wrong signature fails at
/// the `impl` of the task.
///
/// ```ignore
/// pub struct Monitor;
///
/// impl Task for Monitor {
///     type Handles = MonitorHandles;
///
///     fn run<S: Sys>(sys: &S, start: Start, timer: Timer<S>, handles: MonitorHandles) {
///         // The task loop.
///     }
/// }
/// ```
///
/// The compiler refuses an entry whose signature differs from the trait, at the `impl` of the
/// task:
///
/// ```compile_fail,E0053
/// use hs_sophron_task::{Start, Sys, Task, Timer};
///
/// struct Wrong;
///
/// impl Task for Wrong {
///     type Handles = ();
///
///     fn run<S: Sys>(_sys: &S, _start: u32, _timer: Timer<S>, _handles: ()) {}
/// }
/// ```
///
/// A task executable that is not built from Rust meets the binary entry contract instead
/// (SPH-PORT-094).
pub trait Task {
    /// The handles that the build tool generates for the task from the manifest (SPH-PORT-041).
    type Handles;

    /// Runs the task. The start code calls it once for each start, with the task interface, the
    /// start kind and the timer handle (SPH-PORT-004, SPH-PORT-017, SPH-PORT-013). A return from it
    /// is a task fault (SPH-TGT-010).
    fn run<S: Sys>(sys: &S, start: Start, timer: Timer<S>, handles: Self::Handles);
}
