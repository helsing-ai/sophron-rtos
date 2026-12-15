// @relation(SPH-BLD-001, SPH-BLD-008, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The Sophron build tool.
//!
//! [`Manifest::parse`] reads and validates the manifest (SPH-BLD-001, SPH-BLD-002).
//! [`plan`] allocates the region plan (SPH-BLD-005). [`generate`] writes the outputs: the image
//! table, the linker script and the Rust start code with the typed handles (SPH-BLD-006,
//! SPH-BLD-007). Every output is a function of the manifest only (SPH-BLD-008). After the link,
//! [`seal_kernel`] writes the image CRCs into the table of a kernel executable (SPH-BLD-049).
#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    reason = "Tool profile keeps the base panic rules: a panic fails the build"
)]

mod board;
mod devices;
mod generate;
mod health;
mod manifest;
mod regions;
mod seal;
mod validate;

pub use board::{
    Area, Board, BoardCore, BoardPeripheral, Catalogue, DmaDomain, Family, FamilyCore, I2cDevice,
    InterruptLine, InterruptSource, Link, Memory, OutputPin, PeripheralPin, SpiDevice, TaskArea,
    parse_board, parse_family,
};
pub use devices::{Devices, SystemI2cDevice, SystemSpiDevice};
pub use generate::{
    KernelImage, META_LEN, META_OFFSET, Outputs, TaskImage, emit_core_images, emit_task_images,
    generate, image_meta_bytes,
};
pub use manifest::{
    Band, CardDetect, Cell, Core, DmaBuffer, HealthPolicy, Irq, KernelBoard, Manifest, Network,
    Peripheral, Target, Task,
};
pub use regions::{Plan, Region, plan};
pub use seal::{SealFailure, seal_kernel};
pub use validate::ManifestError;
