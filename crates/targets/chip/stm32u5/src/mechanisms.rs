// @relation(SPH-PORT-112, SPH-PORT-113, SPH-PORT-114, SPH-PORT-115, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The hardware safety mechanisms of the STM32U5 that the chip layer enables (SPH-PORT-112): the ECC
//! of the flash (SPH-CHIP-U5-024). The chip gives no means to inject an error into it, so it has no
//! start-up test (SPH-PORT-113). The flash ECC is always on, and the chip layer writes no register of
//! it, so the read-back of SPH-PORT-114 has no register to read. The RAMCFG has an ECC test procedure
//! (RM0456, section 6.3.2), but the chip layer enables no ECC of an SRAM. The chip has no fault pin.

use hs_sophron_shim_core::{Mechanism, MechanismTest};

/// The bound on the time from the start of the non-maskable interrupt of a double flash error to the
/// start of the safe-state operation of the chip layer, in microseconds (SPH-PORT-115): the
/// exception entry, the read of FLASH_ECCR and RCC_CIFR, the clean of the instruction cache, and the
/// decision of the shim core (SPH-SHIM-081). No bench measures the path on this chip, so the bound is
/// an estimate. The decision reads the image area of each task, so its time grows with the number of
/// tasks.
pub const FAULT_PATH_BOUND_US: u32 = 20;

/// The hardware safety mechanisms that the chip layer enables.
pub const SAFETY_MECHANISMS: [Mechanism; 1] = [Mechanism {
    name: "the ECC of the flash",
    faults: "a single-bit error and a double-bit error of a read of a flash word",
    reaction: "a double-bit error raises the non-maskable interrupt, and the shim core commands the safe state unless the error is in data of the running task (SPH-SHIM-081); a single-bit error fails the step of the corrected errors (SPH-CHIP-U5-024)",
    test: MechanismTest::None(
        "RM0456, chapter 7, gives no means to inject an error into the flash ECC",
    ),
    fault_path_us: FAULT_PATH_BOUND_US,
    pin_signal_us: None,
}];

#[cfg(test)]
mod tests;
