// @relation(SPH-PORT-001, SPH-PORT-010, SPH-PORT-011, SPH-PORT-012, SPH-STK-040, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The Sophron portability crate: the returned wait and the plain-type declaration, with the
//! composite plain types.
//!
//! Function crates and device crates depend on this crate and on nothing else of Sophron
//! (SPH-PORT-001). It has no dependency.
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

mod composite;
mod plain;
mod step;

pub use composite::words_of;
#[doc(hidden)]
pub use composite::{put, take};
pub use plain::Plain;
pub use step::Step;

#[cfg(kani)]
mod proofs;
