// @relation(SPH-PORT-005, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Diagnostic output that does not block the caller (SPH-PORT-005).

use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};

/// The number of records that the log holds before it discards new records.
const LOG_CAPACITY: usize = 65_536;

/// One diagnostic record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogRecord {
    /// The time in microseconds.
    pub time_us: u64,
    /// The task index.
    pub task: u8,
    /// The label that the task gave.
    pub label: &'static str,
    /// The value that the task gave.
    pub value: i64,
}

/// The sending side. A full log discards the record, so a task never blocks on it.
#[derive(Clone, Debug)]
pub struct LogSender {
    sender: SyncSender<LogRecord>,
}

impl LogSender {
    /// Sends a record, or discards it when the log is full.
    pub fn send(&self, record: LogRecord) {
        let sent = self.sender.try_send(record);
        if let Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) = sent {
            // A discarded diagnostic does not change task behaviour (SPH-PORT-005).
        }
    }
}

/// Creates a log and gives its two sides.
pub fn channel() -> (LogSender, Receiver<LogRecord>) {
    let (sender, receiver) = sync_channel(LOG_CAPACITY);
    (LogSender { sender }, receiver)
}
