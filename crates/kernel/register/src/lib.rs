// @relation(SPH-PORT-096, SPH-PORT-097, SPH-PORT-098, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The peripheral registers of the Sophron chip layers.
//!
//! A [`Register`] holds an address that the compiler checks: the address is a constant of the build,
//! it is aligned to the access width, and it is inside an address area that the chip layer declares
//! with [`RegisterAreas`] (SPH-PORT-096). The volatile load and store of each width are functions of
//! this crate, and no other crate inlines them (SPH-PORT-098).
//!
//! In a debug build, the compiler adds a check of the pointer to each volatile access, and a failed
//! check calls the panic handler. The safe state accesses registers, so that check makes a call
//! cycle with no stack bound (SPH-PORT-097). The compiler adds the check to the crate that compiles
//! the access, so this crate builds without debug assertions in each profile, and fails to build
//! when a workspace does not state that. The check finds nothing that [`Register::new`] did not
//! find when the chip layer built.
#![cfg_attr(not(test), no_std)]
#![deny(unsafe_code)]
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

// The volatile access of this crate has no check that can call the panic handler only when the crate
// builds without debug assertions (SPH-PORT-097). Each workspace that builds it states
// `debug-assertions = false` for it in its `dev` profile, which each other debug profile inherits.
// Documentation and its examples, and a Kani proof, do not run the access, so they need no such
// build.
#[cfg(all(debug_assertions, not(doc), not(doctest), not(kani)))]
compile_error!(
    "hs-sophron-register builds with debug assertions: state `[profile.dev.package.hs-sophron-register] debug-assertions = false` in the workspace"
);

#[allow(unsafe_code, reason = "the volatile access of a register")]
mod access;
mod register;

pub use register::{Register, RegisterAreas, RegisterArray, Width};
