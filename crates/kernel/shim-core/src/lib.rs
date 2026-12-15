// @relation(SPH-SHIM-001, SPH-SHIM-002, SPH-KRN-002, SPH-PORT-026, SPH-PORT-085, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The Sophron shim core: the part of each architecture shim that is the same on every target
//! (SPH-SHIM-001).
//!
//! [`ShimCore`] turns what the processor reports into kernel events, and applies each kernel
//! outcome through the [`Arch`] and [`Chip`] operations of a target. Every decision of the shim is
//! here, so host tests and bounded proofs reach it with a model of the target (SPH-SHIM-002).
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

mod check;
mod core;
mod fault;
mod march;
mod mechanisms;
mod names;
mod ram;
mod secret;
mod sources;
mod steps;
mod target;

pub use check::{
    BootAreas, DeviceAreas, StartPoint, TaskAreas, area_holds, area_overlaps, areas_hold,
    areas_overlap, contains, continues_after_flash_error, in_regions, region_permitted,
    start_point, zeroed_at_boot, zeroed_at_restart,
};
pub use core::{CoreState, ShimCore, Trap, table_regions_permitted};
pub use fault::{faults_are_free, is_fault_irq};
pub use march::{MarchFailure, MarchMemory, march_c_minus};
pub use mechanisms::{Mechanism, MechanismTest, mechanisms_are_complete};
pub use names::same_name;
pub use ram::{
    AfterRamTest, RESET_STACK_WINDOW, Ram, RamAccess, RamFault, RamPass, RamPlan, reset_window,
    start_up_ram_test, test_rams,
};
pub use secret::{
    MAX_SECRET_REGIONS, SafeStateSteps, SecretRegions, apply_safe_state, find_secret_regions,
    is_secret, secret_region_valid, secret_regions, secret_regions_of,
};
pub use sources::{Delivery, Record, Sources, deliver, line_enabled, released};
pub use steps::{
    AnnexTable, CRC_CHUNK_BYTES, MAX_STEPS, SelfTestStep, StepKind, arch_steps_are_valid,
    chip_steps_are_valid, lists_are_valid, step_at,
};
pub use target::{Arch, Area, Chip, InjectedRead, MAX_REGIONS, Processor, Stack, WordWrite};
