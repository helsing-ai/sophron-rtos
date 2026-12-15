// @relation(DEMO-HOST-005, SPH-STK-040, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The tasks of the recorder demonstration, as a `no_std` library: they use only the task
//! interface, their cell handles and `no_std` crates (DEMO-HOST-005). The recorder reaches the
//! volume through the block driver task, so the same source builds for the host port and for a
//! target. The host executable in `main.rs` holds the start code and the block driver task.
#![cfg_attr(not(test), no_std)]
#![allow(
    missing_docs,
    clippy::expect_used,
    clippy::panic,
    reason = "Baseline profile demonstration: a storage error faults the recorder, and the fault policy applies"
)]

/// The task indices, the notification bits and the handle types of the manifest. They hold no
/// storage, so a task library includes them (SPH-BLD-013).
#[allow(dead_code, reason = "generated declarations for the whole manifest")]
pub mod declarations {
    use crate::types;
    include!(concat!(env!("OUT_DIR"), "/declarations.rs"));
}

pub mod json;
pub mod tasks;
pub mod types;
