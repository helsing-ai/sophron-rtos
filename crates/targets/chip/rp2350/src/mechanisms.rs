// @relation(SPH-PORT-112, SPH-PORT-113, SPH-PORT-114, SPH-PORT-115, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The hardware safety mechanisms of the RP2350 (SPH-PORT-112): none. The SRAM holds no ECC code and
//! no parity, and the chip layer enables neither the glitch detector nor the watchdog. So the chip
//! layer has no mechanism to test (SPH-PORT-113) or to read back (SPH-PORT-114). The guarded ECC read
//! of the OTP protects the read of the device ID only (SPH-CHIP-RP2350-026), and reports no fault of
//! the system.

use hs_sophron_shim_core::Mechanism;

/// The hardware safety mechanisms that the chip layer of each core enables: none.
pub const SAFETY_MECHANISMS: [Mechanism; 0] = [];

#[cfg(test)]
mod tests;
