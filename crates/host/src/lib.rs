// @relation(SPH-HOST-010, SPH-HOST-001, SPH-HOST-002, SPH-HOST-008, SPH-KRN-002, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The Sophron host port: an architecture shim for macOS and Linux.
//!
//! Each task runs on its own thread. A virtual processor lets at most one task thread execute
//! task code at a time (SPH-HOST-001). Every decision is a call to the kernel core, under one
//! lock (SPH-HOST-002). The port preempts a task that executes task code with a signal, and the
//! signal handler parks the thread until the kernel selects the task again (SPH-HOST-003). The
//! crate gives each process that links it a global allocator that holds the park signal back, so
//! that no thread parks inside the allocator (SPH-HOST-014).
//!
//! The host port gives no spatial isolation. All tasks share one address space (SPH-HOST-008).
//! Spatial isolation on a target comes from the memory protection unit and the checked region
//! plan.
#![allow(
    clippy::expect_used,
    clippy::panic,
    clippy::unwrap_used,
    reason = "Baseline profile: a panic in the port signals a bug (H-PANICS-SIGNAL-BUGS)"
)]

mod alloc;
mod block;
mod clock;
mod log;
mod preempt;
mod shared;
mod sys;
mod system;
mod tcp;
mod trace;

pub use block::{BLOCK_BYTES, FileBlockDevice, FileBlockError};
pub use log::LogRecord;
pub use sys::HostSys;
pub use system::{RunEnd, RunReport, System, SystemHandle, TaskEntry};
pub use tcp::{HostTcpError, HostTcpSocket, HostTcpStack};
pub use trace::{TraceKind, TraceRecord};
