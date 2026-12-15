// @relation(SPH-DBG-001, SPH-DBG-040, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The Sophron debug proxy (SPH-DBG-040).
//!
//! The proxy is a gdb remote serial protocol server for a debugger, and a client of the gdb server
//! of an emulator or a debug probe. When the core is halted, it gives one thread for each task of
//! the image table, with the registers of the task. It reads the kernel state only when the core is
//! halted, and passes each other request to the server below (SPH-DBG-042).
//!
//! The proxy presents the state of a target, and no output of it goes into an image.
#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    reason = "Baseline profile tool: a panic in the proxy ends the debug session"
)]

pub mod elf;
pub mod layout;
pub mod proxy;
pub mod rsp;
pub mod threads;
