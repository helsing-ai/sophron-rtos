// @relation(SPH-PORT-091, SPH-SHIM-062, SPH-CHIP-H7-043, SPH-CHIP-H7-044, SPH-PORT-087, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The self-test steps of the STM32H7x3 (SPH-PORT-091). The chip layer states the image CRC step,
//! which the shim core runs (SPH-SHIM-062), and the steps of the corrected memory errors, which
//! `run_chip_step` runs. Each step of the corrected errors reads and resets the count, and fails when
//! the count since its last call is not zero (SPH-PORT-087): a rising count shows a part that ages,
//! and the health policy of the calling task decides.

use hs_sophron_shim_core::{AnnexTable, SelfTestStep, StepKind};

/// The number of image bytes of one call of the image CRC step. The budget of the calling task holds
/// the longest step, so the part is small; one cycle takes the length of the images divided by it
/// calls.
pub const CRC_PART_BYTES: u32 = 1024;

/// The bound on the time of one part of the image CRC step, in microseconds. At 480 MHz the
/// software CRC of one part, at 12 instructions for each byte, takes about 26 µs with no flash wait
/// state; the bound holds four times that for the wait states of the flash. It is an estimate, not
/// a measurement.
pub const CRC_PART_BOUND_US: u32 = 100;

/// The index of the step of the corrected errors of the RAM, in `StepKind::Chip`.
pub const RAM_ERRORS_STEP: u8 = 0;
/// The index of the step of the corrected errors of the flash.
pub const FLASH_ERRORS_STEP: u8 = 1;

/// The bound of a step of the corrected errors: at most twelve register reads and writes of the
/// RAMECC units on the AHB, well below 1 µs at 240 MHz; the bound holds a margin for the bus.
pub const ERRORS_BOUND_US: u32 = 10;

/// The self-test steps of the chip layer, after the steps of the architecture layer.
pub const SELF_TEST_STEPS: [SelfTestStep; 3] = [
    SelfTestStep {
        kind: StepKind::ImageCrc {
            part_bytes: CRC_PART_BYTES,
        },
        part: "flash: the image table, the kernel image and each task image",
        technique: "CRC-32C, a signature of a double word (IEC 61508-7 A.4.4)",
        table: AnnexTable::A5,
        bound_us: CRC_PART_BOUND_US,
    },
    SelfTestStep {
        kind: StepKind::Chip(RAM_ERRORS_STEP),
        part: "RAM: each RAM of RAMECC1 to RAMECC3, the count of corrected errors",
        technique: "SECDED ECC, a modified Hamming code (IEC 61508-7 A.5.6)",
        table: AnnexTable::A6,
        bound_us: ERRORS_BOUND_US,
    },
    SelfTestStep {
        kind: StepKind::Chip(FLASH_ERRORS_STEP),
        part: "flash: both banks, the count of corrected errors",
        technique: "SECDED ECC over each flash word, a word-saving multi-bit redundancy (IEC 61508-7 A.4.1)",
        table: AnnexTable::A5,
        bound_us: ERRORS_BOUND_US,
    },
];

#[cfg(test)]
mod tests;
