// @relation(SPH-HOST-004, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The time base: microseconds of a monotonic clock since the system started, without the time in
//! which the port starts a task thread (SPH-HOST-004).
//!
//! The kernel core charges the time between two events to the task that runs. To start a thread,
//! the host can take tens of milliseconds, for example when it does not schedule the new thread, or
//! when it grows the descriptor table of the process for the park pipe. That time is work of the
//! port, which no task does, so the time base stops while the port does it.

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The monotonic time base of one system.
#[derive(Debug)]
pub struct Clock {
    start: Instant,
    pauses: Mutex<Pauses>,
}

/// The time that the time base did not count.
#[derive(Debug, Default)]
struct Pauses {
    /// The sum of the pauses that ended.
    total: Duration,
    /// The start of the pause that has not ended, or `None`.
    since: Option<Instant>,
}

impl Clock {
    /// Starts the time base at zero.
    pub fn start() -> Clock {
        Clock {
            start: Instant::now(),
            pauses: Mutex::new(Pauses::default()),
        }
    }

    /// Gives the time in microseconds since the start, without the pauses.
    pub fn now_us(&self) -> u64 {
        let pauses = self.pauses.lock().expect("clock lock is not poisoned");
        let end = pauses.since.unwrap_or_else(Instant::now);
        let counted = end
            .saturating_duration_since(self.start)
            .saturating_sub(pauses.total);
        u64::try_from(counted.as_micros()).unwrap_or(u64::MAX)
    }

    /// Gives the duration from now until `time_us`, or zero when it has passed.
    pub fn until(&self, time_us: u64) -> Duration {
        Duration::from_micros(time_us.saturating_sub(self.now_us()))
    }

    /// Runs `work` with the time base stopped. The clock lock is not held while `work` runs, so a
    /// thread that reads the time does not wait for `work`.
    ///
    /// # Panics
    ///
    /// Panics when the time base is already stopped: a nested pause is a bug of the port.
    pub fn run_paused<T>(&self, work: impl FnOnce() -> T) -> T {
        {
            let mut pauses = self.pauses.lock().expect("clock lock is not poisoned");
            assert!(pauses.since.is_none(), "the time base is not stopped twice");
            pauses.since = Some(Instant::now());
        }
        let result = work();
        let mut pauses = self.pauses.lock().expect("clock lock is not poisoned");
        let since = pauses.since.take().expect("the pause started above");
        pauses.total = pauses.total.saturating_add(since.elapsed());
        result
    }
}

#[cfg(test)]
mod tests;
