// @relation(SPH-PORT-091, SPH-SHIM-062, SPH-CHIP-S32K3-025, SPH-PORT-087, SPH-CHIP-S32K3-046, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The self-test steps of the S32K358 (SPH-PORT-091). The chip layer states the image CRC step,
//! which the shim core runs (SPH-SHIM-062), the steps of the corrected memory errors, and the step of
//! the clock monitors, which `run_chip_step` runs. Each step of the corrected errors reads and resets
//! CORR_ERR_CNTn of its ERM channels, and fails when a count since its last call is not zero
//! (SPH-PORT-087); the health policy of the calling task decides. The step of the clock monitors
//! fails when a monitor holds an event (SPH-CHIP-S32K3-046).

use hs_sophron_shim_core::{AnnexTable, SelfTestStep, StepKind};

/// The number of image bytes of one call of the image CRC step. The budget of the calling task holds
/// the longest step, so the part is small; one cycle takes the length of the images divided by it
/// calls.
pub const CRC_PART_BYTES: u32 = 1024;

/// The bound on the time of one part of the image CRC step, in microseconds. At 240 MHz the
/// software CRC of one part, at 12 instructions for each byte, takes about 51 µs with no flash wait
/// state; the bound holds four times that for the wait states of the flash. It is an estimate, not
/// a measurement.
pub const CRC_PART_BOUND_US: u32 = 200;

/// The self-test steps of the chip layer, after the steps of the architecture layer.
pub const SELF_TEST_STEPS: [SelfTestStep; 4] = [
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
        part: "RAM: SRAM0 to SRAM2, the TCM and the caches of CM7_0, the count of corrected errors",
        technique: "SECDED ECC, a modified Hamming code (IEC 61508-7 A.5.6)",
        table: AnnexTable::A6,
        bound_us: ERRORS_BOUND_US,
    },
    SelfTestStep {
        kind: StepKind::Chip(FLASH_ERRORS_STEP),
        part: "flash: the three ports of the flash, the count of corrected errors",
        technique: "SECDED ECC over each flash word, a word-saving multi-bit redundancy (IEC 61508-7 A.4.1)",
        table: AnnexTable::A5,
        bound_us: ERRORS_BOUND_US,
    },
    SelfTestStep {
        kind: StepKind::Chip(CLOCK_MONITORS_STEP),
        part: "clocks: FXOSC, CORE_CLK and AIPS_PLAT_CLK against FIRC and FXOSC, the events of CMU_0, CMU_3 and CMU_4",
        technique: "temporal monitoring with an on-line check at start-up (IEC 61508-7 A.9.5)",
        table: AnnexTable::A11,
        bound_us: ERRORS_BOUND_US,
    },
];

/// The index of the step of the clock monitors.
pub const CLOCK_MONITORS_STEP: u8 = 2;

/// The index of the step of the corrected errors of the RAM, in `StepKind::Chip`.
pub const RAM_ERRORS_STEP: u8 = 0;
/// The index of the step of the corrected errors of the flash.
pub const FLASH_ERRORS_STEP: u8 = 1;

/// The bound of a step of the corrected errors: at most twenty reads and writes of the ERM registers
/// on the peripheral bridge, a few microseconds at 240 MHz; the bound holds a margin for the bus.
pub const ERRORS_BOUND_US: u32 = 20;

#[cfg(test)]
mod tests;
