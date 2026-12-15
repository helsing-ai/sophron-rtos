// @relation(SPH-PORT-112, SPH-PORT-113, SPH-PORT-115, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The hardware safety mechanisms of the STM32H7 that the chip layer enables (SPH-PORT-112): the
//! RAMECC monitors (SPH-CHIP-H7-043), the ECC of the flash (SPH-CHIP-H7-044) and the clock security
//! system on HSE (SPH-CHIP-H7-046). The chip gives no means to inject a fault into any of them, so
//! none has a start-up test (SPH-PORT-113). The chip has no fault pin.

use hs_sophron_shim_core::{Mechanism, MechanismTest};

/// The bound on the time from the start of a fault interrupt to the start of the safe-state
/// operation of the chip layer, in microseconds (SPH-PORT-115): the exception entry, the trap path of
/// the shim core, the read and clear of at most 26 status registers of the RAMECC units and the flash
/// banks, and the call of the safe state. At 480 MHz each access through the bus matrix takes well under 1 µs, so
/// the bound holds a margin. No bench measures the path on this chip, so the bound is an estimate.
/// The bench of the S32K3 measures the same path of the shim core and of the ARMv7-M layer, there
/// with no read of a status register, well under the bound at 240 MHz with the caches off.
pub const FAULT_PATH_BOUND_US: u32 = 20;

/// The hardware safety mechanisms that the chip layer enables.
pub const SAFETY_MECHANISMS: [Mechanism; 3] = [
    Mechanism {
        name: "the RAMECC monitors of RAMECC1, RAMECC2 and RAMECC3",
        faults: "a single-bit error and a double-bit error of a read of a RAM, and a double-bit error of a byte write",
        reaction: "a double-bit error commands the safe state through the RAMECC interrupt; a single-bit error is counted for the step of the corrected errors (SPH-CHIP-H7-043)",
        test: MechanismTest::None(
            "RM0433, chapter 3, gives no register that injects an error into the ECC of a RAM",
        ),
        fault_path_us: FAULT_PATH_BOUND_US,
        pin_signal_us: None,
    },
    Mechanism {
        name: "the ECC of each flash bank",
        faults: "a single-bit error and a double-bit error of a read of a 256-bit flash word",
        reaction: "a double-bit error commands the safe state through the flash interrupt; a single-bit error is counted for the step of the corrected errors (SPH-CHIP-H7-044)",
        test: MechanismTest::None(
            "RM0433, chapter 4, gives no register that injects an error into the flash ECC, and forbids a second program of a flash word (section 4.3.9), the only other way to make an error",
        ),
        fault_path_us: FAULT_PATH_BOUND_US,
        pin_signal_us: None,
    },
    Mechanism {
        name: "the clock security system on HSE",
        faults: "a failure of the HSE clock",
        reaction: "the non-maskable interrupt commands the safe state (SPH-CHIP-H7-046)",
        test: MechanismTest::None(
            "the chip cannot stop the HSE clock of the board, and the clock security system has no test mode (RM0433, section 8.5.3)",
        ),
        fault_path_us: FAULT_PATH_BOUND_US,
        pin_signal_us: None,
    },
];

#[cfg(test)]
mod tests;
