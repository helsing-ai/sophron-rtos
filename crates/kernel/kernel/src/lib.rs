// @relation(SPH-KRN-001, SPH-KRN-005, SPH-STK-041, SPH-STK-002, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The Sophron kernel core: a deterministic state machine.
//!
//! Each kernel decision is made by [`Kernel::step`], which takes one [`Event`] and gives one
//! [`Outcome`]. The core does no input or output, reads no clock and holds no code for an
//! architecture (SPH-KRN-001). An architecture shim gives the events and applies the outcomes
//! (SPH-KRN-002). All state has a size fixed at compile time (SPH-KRN-005).
//!
//! The core never returns an error. A defect in the configuration, in the shim, or in a safety
//! task puts the kernel into the halted state, in which every outcome commands the safe state.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::float_arithmetic,
    clippy::integer_division,
    clippy::large_stack_arrays,
    clippy::mem_forget,
    clippy::string_slice
)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects
    )
)]

mod config;
mod control;
mod event;
mod fault;
mod ipc;
mod kernel;
mod period;
#[cfg(feature = "monitor")]
mod snapshot;
// The F* lemmas of the module name its predicates in text that rustc does not read.
#[cfg(hax)]
#[allow(dead_code, reason = "the F* proof reads each predicate")]
mod spec;
mod state;

pub use config::{Config, ConfigError, IrqConfig, MAX_IRQS, TaskConfig};
pub use event::{ContractViolation, Event, EventKind, HaltReason, Outcome, Transfer};
pub use kernel::Kernel;
#[cfg(feature = "monitor")]
pub use snapshot::Snapshot;

#[cfg(kani)]
mod proofs;
