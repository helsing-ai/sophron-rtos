// @relation(SPH-PORT-091, SPH-SHIM-062, SPH-CHIP-U5-024, SPH-PORT-087, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The self-test steps of the STM32U5 (SPH-PORT-091). The chip layer states the image CRC step,
//! which the shim core runs (SPH-SHIM-062), and the step of the corrected errors of the flash, which
//! `run_chip_step` runs (SPH-CHIP-U5-024). The step reads and clears ECCC in FLASH_ECCR, and fails
//! when it was set: ECCC and ECCD record a new error only after both are clear, so each call clears
//! the flag (SPH-PORT-087). A double error sets ECCD and raises the non-maskable interrupt, which the
//! architecture layer gives to the halt entry.

use hs_sophron_shim_core::{AnnexTable, SelfTestStep, StepKind};

/// The number of image bytes of one call of the image CRC step. The budget of the calling task holds
/// the longest step, so the part is small; one cycle takes the length of the images divided by it
/// calls.
pub const CRC_PART_BYTES: u32 = 1024;

/// The bound on the time of one part of the image CRC step, in microseconds. At 160 MHz the
/// software CRC of one part, at 12 instructions for each byte, takes about 77 µs with no wait state;
/// the bound holds about four times that for the wait states of the flash. It is an estimate, not a
/// measurement.
pub const CRC_PART_BOUND_US: u32 = 300;

/// The index of the step of the corrected errors of the flash, in `StepKind::Chip`.
pub const FLASH_ERRORS_STEP: u8 = 0;

/// The bound of the step of the corrected errors: one read and one write of FLASH_ECCR on the AHB,
/// well below 1 µs at 160 MHz; the bound holds a margin for the bus.
pub const ERRORS_BOUND_US: u32 = 10;

/// FLASH_ECCR.ECCC, bit 30: an ECC error was corrected (RM0456, section 7.9.11). The bit clears on a
/// write of 1.
pub const ECCR_ECCC: u32 = 1 << 30;
/// FLASH_ECCR.ECCD, bit 31: a double ECC error was detected, which raises the non-maskable
/// interrupt. The step writes 0 to it, so that the step does not clear it.
pub const ECCR_ECCD: u32 = 1 << 31;
/// FLASH_ECCR.ECCIE, bit 24, which stays clear: the step reads the flag, so the chip layer needs no
/// interrupt for a corrected error (SPH-CHIP-U5-024).
pub const ECCR_ECCIE: u32 = 1 << 24;

/// Gives the word that clears ECCC in FLASH_ECCR when `eccr` holds it set: ECCC, and no other bit,
/// so that ECCD and ECCIE keep their values (SPH-CHIP-U5-024).
pub const fn eccc_clear(eccr: u32) -> u32 {
    eccr & ECCR_ECCC
}

/// Tells whether the step passes for the value `eccr` of FLASH_ECCR: no corrected error since the
/// last call (SPH-CHIP-U5-024, SPH-PORT-087).
pub const fn no_corrected_error(eccr: u32) -> bool {
    eccr & ECCR_ECCC == 0
}

/// The self-test steps of the chip layer, after the steps of the architecture layer.
pub const SELF_TEST_STEPS: [SelfTestStep; 2] = [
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
        kind: StepKind::Chip(FLASH_ERRORS_STEP),
        part: "flash: both banks, the flag of a corrected error",
        technique: "SECDED ECC over each flash quad-word, a word-saving multi-bit redundancy (IEC 61508-7 A.4.1)",
        table: AnnexTable::A5,
        bound_us: ERRORS_BOUND_US,
    },
];

#[cfg(test)]
mod tests;
