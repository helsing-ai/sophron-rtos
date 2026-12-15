// @relation(SPH-CHIP-U5-009, SPH-CHIP-U5-010, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The locks of the Secure configuration (SPH-CHIP-U5-009, SPH-CHIP-U5-010). The values are here for
//! the host tests; the register access is in the target build.

/// SYSCFG_CSLCKR.LOCKSVTAIRCR, bit 0: VTOR_S and the PRIS and BFHFNMINS bits of AIRCR (RM0456,
/// section 15.3.5).
pub const CSLCKR_LOCKSVTAIRCR: u32 = 1;
/// SYSCFG_CSLCKR.LOCKSMPU, bit 1: the Secure MPU, which stays unlocked, because it changes at each
/// context switch.
pub const CSLCKR_LOCKSMPU: u32 = 1 << 1;
/// SYSCFG_CSLCKR.LOCKSAU, bit 2: the SAU.
pub const CSLCKR_LOCKSAU: u32 = 1 << 2;
/// The value of SYSCFG_CSLCKR: the SAU, VTOR_S and AIRCR locked until reset, and the Secure MPU not
/// locked (SPH-CHIP-U5-010).
pub const CSLCKR_VALUE: u32 = CSLCKR_LOCKSAU | CSLCKR_LOCKSVTAIRCR;

/// GTZC1_TZSC_CR.LCK and GTZC2_TZSC_CR.LCK, bit 0: the TZSC configuration locked until reset
/// (RM0456, sections 5.6.1 and 5.9.1; SPH-CHIP-U5-009).
pub const TZSC_CR_LCK: u32 = 1;

#[cfg(test)]
mod tests;
