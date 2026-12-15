// @relation(SPH-PORT-112, SPH-PORT-113, SPH-PORT-114, SPH-PORT-115, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The hardware safety mechanisms of the MPS3 machine mps3-an524 (SPH-PORT-112): none. QEMU models no
//! ECC, no fault collection unit and no clock monitor of the AN524 FPGA image, so the chip layer
//! enables no mechanism, and has none to test (SPH-PORT-113) or to read back (SPH-PORT-114).

use hs_sophron_shim_core::Mechanism;

/// The hardware safety mechanisms that the chip layer enables: none.
pub const SAFETY_MECHANISMS: [Mechanism; 0] = [];

#[cfg(test)]
mod tests;
