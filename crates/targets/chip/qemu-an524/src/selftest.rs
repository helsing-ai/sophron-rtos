// @relation(SPH-PORT-091, SPH-SHIM-062, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The self-test steps of the QEMU MPS3 AN524 machine (SPH-PORT-091). The chip layer states the
//! image CRC step, which the shim core runs (SPH-SHIM-062). A step of the chip layer, for example a
//! count of corrected memory errors, takes the next index of the kind `StepKind::Chip`.

use hs_sophron_shim_core::{AnnexTable, SelfTestStep, StepKind};

/// The number of image bytes of one call of the image CRC step. The budget of the calling task holds
/// the longest step, so the part is small; one cycle takes the length of the images divided by it
/// calls.
pub const CRC_PART_BYTES: u32 = 1024;

/// The bound on the time of one part of the image CRC step, in microseconds. At the 32 MHz clock of
/// the machine, the software CRC of one part, at 12 instructions for each byte, takes about 384 µs;
/// the bound holds about two and a half times that. It is an estimate, not a measurement.
pub const CRC_PART_BOUND_US: u32 = 1000;

/// The self-test steps of the chip layer, after the steps of the architecture layer.
pub const SELF_TEST_STEPS: [SelfTestStep; 1] = [SelfTestStep {
    kind: StepKind::ImageCrc {
        part_bytes: CRC_PART_BYTES,
    },
    part: "flash: the image table, the kernel image and each task image",
    technique: "CRC-32C, a signature of a double word (IEC 61508-7 A.4.4)",
    table: AnnexTable::A5,
    bound_us: CRC_PART_BOUND_US,
}];

#[cfg(test)]
mod tests;
