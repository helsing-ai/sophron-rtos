// @relation(SPH-CHIP-L4-035, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The report of the non-maskable interrupt of the STM32L431 (SPH-CHIP-L4-035, SPH-PORT-108): the address
//! of a double error of the flash ECC from FLASH_ECCR. The decision is here for the host tests; the
//! register access is in the target build.
//!
//! Three causes raise the interrupt: a double error of the flash ECC (RM0394, section 3.3.2), a
//! failure of the HSE that the clock security system finds (section 6.4.7), and a parity error of
//! SRAM2 (section 2.4.1). FLASH_ECCR gives the offset of the failing double word in the one bank of
//! the part in ADDR_ECC (section 3.7.7).

/// FLASH_ECCR.ECCD, bit 31: a double error (RM0394, section 3.7.7).
pub const ECCR_ECCD: u32 = 1 << 31;
/// FLASH_ECCR.ECCC, bit 30: a corrected error.
pub const ECCR_ECCC: u32 = 1 << 30;
/// FLASH_ECCR.ECCIE, bit 24: the interrupt of a corrected error, which the chip layer keeps.
pub const ECCR_ECCIE: u32 = 1 << 24;
/// FLASH_ECCR.SYSF_ECC, bit 20: the error is in the system flash memory.
pub const ECCR_SYSF_ECC: u32 = 1 << 20;
/// FLASH_ECCR.ADDR_ECC, bits 18:0: the offset of the failing double word in the bank.
pub const ECCR_ADDR_ECC: u32 = 0x7_FFFF;
/// RCC_CIFR.CSSF, bit 8: the clock security system found a failure of the HSE (RM0394,
/// section 6.4.7).
pub const CIFR_CSSF: u32 = 1 << 8;
/// SYSCFG_CFGR2.SPF, bit 8: a parity error of SRAM2 (RM0394, section 9.2.8).
pub const CFGR2_SPF: u32 = 1 << 8;
/// The first address of the main flash memory (RM0394, section 3.3.1).
pub const FLASH_BASE: u32 = 0x0800_0000;

/// Gives the address of the double error of the flash ECC of the report, from the value `eccr` of
/// FLASH_ECCR, or `None` (SPH-CHIP-L4-035). It gives `None` when the clock security system flagged a
/// failure of the HSE in `cifr` (RCC_CIFR) or SRAM2 flagged a parity error in `cfgr2`
/// (SYSCFG_CFGR2), so that the interrupt commands the safe state and the other cause is not lost.
/// The chip records a new address only while ECCC and ECCD are clear (RM0394, section 3.3.2), so a
/// report with ECCC set, or an error in the system flash, also gives `None`.
pub fn report_address(eccr: u32, cifr: u32, cfgr2: u32) -> Option<u32> {
    let double = eccr & ECCR_ECCD != 0;
    let corrected = eccr & ECCR_ECCC != 0;
    let system = eccr & ECCR_SYSF_ECC != 0;
    let other_cause = cifr & CIFR_CSSF != 0 || cfgr2 & CFGR2_SPF != 0;
    if !double || corrected || system || other_cause {
        return None;
    }
    // ADDR_ECC is below 512 Kbytes, so it shares no bit with the base.
    Some(FLASH_BASE | (eccr & ECCR_ADDR_ECC))
}

/// Gives the word that clears ECCD and ECCC in FLASH_ECCR, so that the chip records the next error,
/// and keeps ECCIE (RM0394, section 3.7.7).
pub const fn eccr_clear(eccr: u32) -> u32 {
    eccr & (ECCR_ECCD | ECCR_ECCC | ECCR_ECCIE)
}

#[cfg(test)]
mod tests;
