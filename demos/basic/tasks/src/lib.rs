// @relation(SPH-STK-040, SPH-PORT-003, SPH-PORT-004, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The tasks of the demonstration system, as a `no_std` library: they use only the task
//! interface, the cells and their handles, so the same source builds for the host port and for a
//! target (SPH-STK-040). The host executable in `main.rs` holds the start code and the host
//! devices.
#![no_std]
#![allow(
    missing_docs,
    clippy::panic,
    reason = "Baseline profile demonstration; generated code has its own documentation"
)]

/// The task indices, the notification bits and the handle types of the manifest. They hold no
/// storage, so a task library includes them (SPH-BLD-013).
#[allow(dead_code, reason = "generated declarations for the whole manifest")]
pub mod declarations {
    include!(concat!(env!("OUT_DIR"), "/declarations.rs"));
}

pub mod tasks;
