// @relation(SPH-CHIP-U5-024, SPH-PORT-108, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The report of the non-maskable interrupt of the STM32U575 and the STM32U585 (SPH-PORT-108,
//! SPH-CHIP-U5-024): the address of a double error of the flash ECC from FLASH_ECCR and the bank
//! layout of FLASH_OPTR. The decision is here for the host tests; the register access is in the
//! target build.
//!
//! FLASH_ECCR gives the bank of the error in BK_ECC and its offset in the bank in ADDR_ECC (RM0456,
//! section 7.9.11). BK_ECC names the bank whatever SWAP_BANK is (RM0456, section 7.5.8). The bank
//! layout follows from the flash size in FLASH_SIZE and from DUALBANK (RM0456, sections 7.9.13 and
//! 76.2, table 52). A 2-Mbyte part has two banks of 1 Mbyte, and DUALBANK applies to it not. A
//! 1-Mbyte part has one bank of 1 Mbyte with DUALBANK clear, and two banks of 512 Kbytes with it
//! set. SWAP_BANK places bank 2 at the lower address range of a part with two banks.

use crate::selftest::{ECCR_ECCC, ECCR_ECCD};

/// FLASH_ECCR.BK_ECC, bit 21: the error is in bank 2 (RM0456, section 7.9.11).
pub const ECCR_BK_ECC: u32 = 1 << 21;
/// FLASH_ECCR.SYSF_ECC, bit 22: the error is in the system flash memory (RM0456, section 7.9.11).
pub const ECCR_SYSF_ECC: u32 = 1 << 22;
/// FLASH_ECCR.ADDR_ECC, bits 20:0: the offset of the failing quad-word in its bank.
pub const ECCR_ADDR_ECC: u32 = 0x1F_FFFF;
/// FLASH_OPTR.SWAP_BANK, bit 20 (RM0456, section 7.9.13).
pub const OPTR_SWAP_BANK: u32 = 1 << 20;
/// FLASH_OPTR.DUALBANK, bit 21 (RM0456, section 7.9.13).
pub const OPTR_DUALBANK: u32 = 1 << 21;
/// FLASH_SIZE of a 2-Mbyte part, in Kbytes (RM0456, section 76.2).
pub const TWO_MBYTES: u16 = 0x800;
/// FLASH_SIZE of a 1-Mbyte part, in Kbytes (RM0456, section 76.2).
pub const ONE_MBYTE: u16 = 0x400;
/// Gives FLASH_SIZE from the word at its address: the low 16 bits (RM0456, section 76.2).
pub const fn flash_size_of(word: u32) -> u16 {
    let [low, high, _, _] = word.to_le_bytes();
    u16::from_le_bytes([low, high])
}

/// The size of a bank of 1 Mbyte.
const MBYTE: u32 = 0x10_0000;
/// The size of a bank of 512 Kbytes: a bank of a 1-Mbyte part with DUALBANK set (RM0456, table 52,
/// note 1).
const HALF_MBYTE: u32 = 0x8_0000;
/// The first address of the flash at its Secure alias (RM0456, table 6), at which the chip layer and
/// the image table name each flash address (SPH-CHIP-U5-003).
pub const FLASH_SECURE_BASE: u32 = 0x0C00_0000;

/// RCC_CIFR.CSSF, bit 10: the clock security system found a failure of HSE, which raises the
/// non-maskable interrupt (RM0456, section 11.8.19).
pub const CIFR_CSSF: u32 = 1 << 10;

/// Gives the address of the double flash error of the report, or `None` when the clock security
/// system also flagged a failure of HSE in `cifr`, the value of RCC_CIFR (SPH-PORT-108). A flash
/// error with a clock failure then commands the safe state, so the clock failure is not lost. The
/// chip layer sets ECCNMI for no SRAM, so the RAMCFG raises no non-maskable interrupt
/// (SPH-CHIP-U5-024).
pub fn report_address(eccr: u32, optr: u32, flash_size: u16, cifr: u32) -> Option<u32> {
    if cifr & CIFR_CSSF != 0 {
        return None;
    }
    double_error_address(eccr, optr, flash_size)
}

/// Gives the address of a double error of the flash ECC at the Secure alias, from the value `eccr` of
/// FLASH_ECCR, the value `optr` of FLASH_OPTR and the value `flash_size` of FLASH_SIZE, or `None`
/// when the register names no double error whose address the chip recorded (SPH-PORT-108). The chip
/// records a new address only while ECCC and ECCD are clear, so a report with ECCC set, an error in
/// the system flash, or a flash size that the chip layer does not know gives `None`.
pub fn double_error_address(eccr: u32, optr: u32, flash_size: u16) -> Option<u32> {
    let double = eccr & ECCR_ECCD != 0;
    let corrected = eccr & ECCR_ECCC != 0;
    let system = eccr & ECCR_SYSF_ECC != 0;
    if !double || corrected || system {
        return None;
    }
    let Some(banks) = bank_layout(optr, flash_size) else {
        return None;
    };
    let offset = eccr & ECCR_ADDR_ECC;
    let bank_two = eccr & ECCR_BK_ECC != 0;
    if offset >= banks.bank_bytes || (bank_two && !banks.dual) {
        return None;
    }
    let swapped = banks.dual && optr & OPTR_SWAP_BANK != 0;
    let upper = bank_two != swapped;
    let bank_base = if upper { banks.bank_bytes } else { 0 };
    // The offset is below the bank size, a power of two, so it shares no bit with the bank base.
    FLASH_SECURE_BASE.checked_add(bank_base | offset)
}

/// The banks of the flash: the size of each bank, and whether the flash has two.
struct Banks {
    bank_bytes: u32,
    dual: bool,
}

/// Gives the bank layout of the flash from FLASH_OPTR and FLASH_SIZE, or `None` for a flash size
/// that the STM32U575 and the STM32U585 do not have.
fn bank_layout(optr: u32, flash_size: u16) -> Option<Banks> {
    if flash_size == TWO_MBYTES {
        return Some(Banks {
            bank_bytes: MBYTE,
            dual: true,
        });
    }
    if flash_size != ONE_MBYTE {
        return None;
    }
    if optr & OPTR_DUALBANK != 0 {
        return Some(Banks {
            bank_bytes: HALF_MBYTE,
            dual: true,
        });
    }
    Some(Banks {
        bank_bytes: MBYTE,
        dual: false,
    })
}

/// Gives the word that clears ECCD and ECCC in FLASH_ECCR, so that the chip records the next error
/// (RM0456, section 7.9.11).
pub const fn eccr_clear(eccr: u32) -> u32 {
    eccr & (ECCR_ECCD | ECCR_ECCC)
}

#[cfg(test)]
mod tests;
