// @relation(SPH-CELL-002, SPH-CELL-003, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Sophron single-writer latest-value cells and single-writer rings.
//!
//! A publish and a read make no system call, take no lock and disable no interrupt. Each access
//! to shared memory is an atomic access (SPH-CELL-002). Cells and rings are constructible at
//! compile time with zero storage (SPH-CELL-003), so the build tool places them as statics.
//!
//! One writer exists for each object. The build tool generates the only call to `writer`, in
//! the start code of the writer task that the manifest names (SPH-CELL-004). On a target with a
//! memory protection unit, only that task has a writable region over the object (SPH-BLD-005).
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
// Cells and rings are statics that the build tool places with `const fn new`. A `Default`
// implementation would be code that no build uses, with no structural coverage (HA-NO-DEAD-CODE).
#![allow(clippy::new_without_default)]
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

mod cell;
mod ring;
mod seq;

pub use cell::{Cell, CellReader, CellWriter, MAX_READ_ATTEMPTS};
pub use ring::{Ring, RingRead, RingReader, RingWriter};
