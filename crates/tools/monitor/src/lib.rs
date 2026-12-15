// @relation(SPH-DBG-060, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The system monitor of a debug build (SPH-DBG-060).
//!
//! The kernel image gives [`Status::record`] each event that the shim core gives the kernel core,
//! the outcome of the event, and the fault record of the kernel core. The status block holds, for
//! each task, its state, its activations, its run time, its faults of each kind, its restarts and
//! its budget overruns, and the number of each interrupt. A monitor task reads the block and
//! reports it through a read-only region. The record makes no decision of the system.
#![cfg_attr(not(test), no_std)]
#![deny(unsafe_code)]

mod access;
mod changes;
mod status;

pub use access::{STATUS_WORDS, StatusReader, write_status};
pub use changes::{Change, changes};
pub use status::{FAULT_KINDS, IRQ_SLOTS, MAGIC, State, Status, TaskStatus, fault_index};
