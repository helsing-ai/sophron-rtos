// @relation(SPH-PORT-013, SPH-PORT-014, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The timer handle of a task (SPH-PORT-013, SPH-PORT-014).
//!
//! A task has one timer. The start code gives the task one [`Timer`], which holds the task
//! interface and the notification bit of the timer; task code cannot create one. Only the handle
//! arms and disarms the timer, so the compiler proves that a period and a delay do not use the timer
//! at the same time: each needs exclusive access to the handle. The QM io crate gives the
//! `embedded-hal` delay trait over the handle, so this Safety crate depends on no other crate.

use crate::abi::Syscall;
use crate::sys::Sys;

/// The timer handle of a task.
pub struct Timer<S: Sys> {
    sys: S,
    bit: u32,
}

impl<S: Sys> Timer<S> {
    /// Creates the timer handle of the task. Only the start code calls this, one time for each start
    /// of the task (SPH-PORT-013). `bit` is the notification bit that the build tool gives the timer
    /// (SPH-BLD-017).
    #[doc(hidden)]
    pub fn from_start_code(sys: S, bit: u32) -> Timer<S> {
        Timer { sys, bit }
    }

    /// Gives the notification bit that the timer posts.
    pub fn bit(&self) -> u32 {
        self.bit
    }

    /// Arms the timer to post its bit at `deadline_us` (SPH-PORT-014).
    pub fn arm(&mut self, deadline_us: u64) {
        let result = self.sys.call(Syscall::SetTimer {
            deadline_us,
            bits: self.bit,
        });
        self.sys.expect_done(result);
    }

    /// Disarms the timer (SPH-PORT-014).
    pub fn disarm(&mut self) {
        let result = self.sys.call(Syscall::ClearTimer);
        self.sys.expect_done(result);
    }

    /// Blocks the task for at least `us` microseconds (SPH-PORT-013). The kernel charges the task no
    /// processor time while it waits. A notification of the timer bit that was pending before the
    /// call does not end the delay early. The timer is disarmed at the end.
    pub fn delay_us(&mut self, us: u32) {
        let deadline = self.sys.now_us().saturating_add(u64::from(us));
        self.arm(deadline);
        // HA-ALLOW(HA-BOUNDED-LOOP): each iteration waits in a receive; the timer ends the loop at the deadline.
        loop {
            let _ = self.sys.recv(self.bit, false);
            let elapsed = self.sys.now_us() >= deadline;
            if elapsed {
                break;
            }
        }
        self.disarm();
    }
}

/// Gives the number of whole microseconds that is at least `ns` nanoseconds.
pub fn microseconds_of(ns: u32) -> u32 {
    let whole = ns.checked_div(1000).unwrap_or(0);
    let exact = whole.saturating_mul(1000) == ns;
    if exact {
        return whole;
    }
    whole.saturating_add(1)
}
