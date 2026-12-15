// @relation(SPH-PORT-091, SPH-SHIM-061, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The self-test steps of the architecture layer for RV32 with the physical memory protection unit (SPH-PORT-091): the read-back of the
//! region registers, which the shim core runs with the region plan of the calling task
//! (SPH-SHIM-061).

use hs_sophron_shim_core::{AnnexTable, SelfTestStep, StepKind};

/// The bound on the time of the read-back step, in microseconds. The step reads the address and
/// configuration registers of the dynamic entries, a read of each CSR and a comparison with the
/// encoded region, about 400 instructions in all. At the 150 MHz clock of the RP2350, the only
/// target of the layer, that takes about 3 µs; the bound holds about seven times that. It is an
/// estimate, not a measurement.
pub const READ_BACK_BOUND_US: u32 = 20;

/// The self-test steps of the architecture layer, before the steps of the chip layer.
pub const SELF_TEST_STEPS: [SelfTestStep; 1] = [SelfTestStep {
    kind: StepKind::MpuReadBack,
    part: "memory protection unit: pmpaddr and pmpcfg of each dynamic entry",
    technique: "read-back of each region register against the region plan of the calling task",
    table: AnnexTable::A8,
    bound_us: READ_BACK_BOUND_US,
}];

#[cfg(test)]
mod tests;
