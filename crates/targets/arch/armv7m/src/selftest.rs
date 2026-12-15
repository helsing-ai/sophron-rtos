// @relation(SPH-PORT-091, SPH-SHIM-061, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The self-test steps of the architecture layer for ARMv7-M with PMSAv7 (SPH-PORT-091): the read-back of the
//! region registers, which the shim core runs with the region plan of the calling task
//! (SPH-SHIM-061).

use hs_sophron_shim_core::{AnnexTable, SelfTestStep, StepKind};

/// The bound on the time of the read-back step, in microseconds. The step reads each of up to 16
/// region slots: a write of MPU_RNR, a read of MPU_RBAR and MPU_RASR, and a comparison with the
/// encoded region, about 1 000 instructions in all, plus MPU_CTRL. At the 25 MHz clock of the
/// slowest target of the layer, the QEMU MPS2 machines, that takes about 40 µs; the bound holds
/// about two and a half times that. It is an estimate, not a measurement.
pub const READ_BACK_BOUND_US: u32 = 100;

/// The self-test steps of the architecture layer, before the steps of the chip layer.
pub const SELF_TEST_STEPS: [SelfTestStep; 1] = [SelfTestStep {
    kind: StepKind::MpuReadBack,
    part: "memory protection unit: MPU_RNR, MPU_RBAR, MPU_RASR and MPU_CTRL",
    technique: "read-back of each region register against the region plan of the calling task",
    table: AnnexTable::A8,
    bound_us: READ_BACK_BOUND_US,
}];

#[cfg(test)]
mod tests;
