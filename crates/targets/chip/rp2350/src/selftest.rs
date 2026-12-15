// @relation(SPH-PORT-091, SPH-SHIM-062, SPH-CHIP-RP2350-027, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The self-test steps of the RP2350 (SPH-PORT-091). The chip layer states the image CRC step,
//! which the shim core runs (SPH-SHIM-062), and no other step.
//!
//! The RP2350 has no RAM error detection: its SRAM holds no ECC code and no parity, so no memory
//! error report exists, and the chip layer states no memory error step (SPH-CHIP-RP2350-027,
//! SPH-AC-046). It gives no CRC operation either: the CRC of the DMA sniffer computes only the
//! polynomial of IEEE 802.3 (RP2350 datasheet, section 12.6.8.2), so the shim core computes CRC-32C
//! in software (SPH-PORT-101, SPH-SHIM-058).

use hs_sophron_shim_core::{AnnexTable, SelfTestStep, StepKind};

/// The number of image bytes of one call of the image CRC step. The budget of the calling task holds
/// the longest step, so the part is small; one cycle takes the length of the images divided by it
/// calls.
pub const CRC_PART_BYTES: u32 = 1024;

/// The bound on the time of one part of the image CRC step, in microseconds. At 150 MHz the
/// software CRC of one part, at 12 instructions for each byte, takes about 82 µs with no wait; the
/// bound holds about five times that for the cache misses of the execute-in-place flash. It is an
/// estimate, not a measurement.
pub const CRC_PART_BOUND_US: u32 = 400;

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
