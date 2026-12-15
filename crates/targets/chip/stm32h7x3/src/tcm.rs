// @relation(SPH-CHIP-H7-049, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The DTCM control of the STM32H7, which the memory preparation writes (SPH-CHIP-H7-049). The
//! values are here, so that a host test holds them; the write is in the target build.

/// CM7_DTCMCR, the DTCM control register of the Cortex-M7 (Arm Cortex-M7 Devices Generic User Guide,
/// section 4.9.1).
pub const DTCMCR: u32 = 0xE000_EF94;

/// CM7_DTCMCR.EN (bit 0): the DTCM is enabled.
pub const DTCMCR_EN: u32 = 1 << 0;
/// CM7_DTCMCR.RMW (bit 1): a write narrower than the TCM is a read-modify-write.
pub const DTCMCR_RMW: u32 = 1 << 1;

/// EN and RMW set, RETEN clear: the value that a reset of the STM32H743 gives. Earlier code that
/// starts the image with no reset can leave EN clear. SZ is read-only.
pub const DTCMCR_VALUE: u32 = DTCMCR_EN | DTCMCR_RMW;

#[cfg(test)]
mod tests;
