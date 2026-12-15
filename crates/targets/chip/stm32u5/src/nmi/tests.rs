// @relation(SPH-CHIP-U5-024, SPH-PORT-108, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the report of the non-maskable interrupt of the STM32U5: the address from FLASH_ECCR and
//! the bank layout of FLASH_OPTR (RM0456, sections 7.5.8, 7.9.11 and 7.9.13).

use super::*;

/// A double error with no corrected error flagged, at offset `offset` of bank 2 when `bank_two`.
fn double(offset: u32, bank_two: bool) -> u32 {
    let bank = if bank_two { ECCR_BK_ECC } else { 0 };
    ECCR_ECCD | bank | offset
}

/// A 2-Mbyte part has two banks of 1 Mbyte, whatever DUALBANK is: bank 2 is the upper Mbyte, and
/// SWAP_BANK places it at the lower one. BK_ECC names the bank whatever SWAP_BANK is.
/// @relation(SPH-PORT-108, SPH-CHIP-U5-024, scope=function, role=Verifies)
#[test]
fn a_two_mbyte_part_has_two_banks_of_one_mbyte() {
    for dualbank in [0, OPTR_DUALBANK] {
        let swapped = dualbank | OPTR_SWAP_BANK;
        assert_eq!(
            double_error_address(double(0x2000, false), dualbank, TWO_MBYTES),
            Some(0x0C00_2000)
        );
        assert_eq!(
            double_error_address(double(0x2000, true), dualbank, TWO_MBYTES),
            Some(0x0C10_2000)
        );
        assert_eq!(
            double_error_address(double(0x2000, false), swapped, TWO_MBYTES),
            Some(0x0C10_2000)
        );
        assert_eq!(
            double_error_address(double(0x2000, true), swapped, TWO_MBYTES),
            Some(0x0C00_2000)
        );
        assert_eq!(
            double_error_address(double(0xF_FFF0, true), dualbank, TWO_MBYTES),
            Some(0x0C1F_FFF0),
            "the last quad-word"
        );
        assert_eq!(
            double_error_address(double(0x10_0000, false), dualbank, TWO_MBYTES),
            None,
            "an offset past one Mbyte"
        );
    }
}

/// A 1-Mbyte part with DUALBANK set has two banks of 512 Kbytes, and bank 2 starts at 0x0C08_0000
/// (RM0456, table 52, note 1).
/// @relation(SPH-PORT-108, SPH-CHIP-U5-024, scope=function, role=Verifies)
#[test]
fn a_one_mbyte_dual_bank_part_has_two_banks_of_512_kbytes() {
    let dual = OPTR_DUALBANK;
    let swapped = OPTR_DUALBANK | OPTR_SWAP_BANK;
    assert_eq!(
        double_error_address(double(0x2000, false), dual, ONE_MBYTE),
        Some(0x0C00_2000)
    );
    assert_eq!(
        double_error_address(double(0x2000, true), dual, ONE_MBYTE),
        Some(0x0C08_2000)
    );
    assert_eq!(
        double_error_address(double(0x2000, false), swapped, ONE_MBYTE),
        Some(0x0C08_2000)
    );
    assert_eq!(
        double_error_address(double(0x2000, true), swapped, ONE_MBYTE),
        Some(0x0C00_2000)
    );
    assert_eq!(
        double_error_address(double(0x8_0000, true), dual, ONE_MBYTE),
        None,
        "an offset past 512 Kbytes"
    );
}

/// A 1-Mbyte part with DUALBANK clear has one bank of 1 Mbyte, so an error in bank 2 cannot occur.
/// @relation(SPH-PORT-108, SPH-CHIP-U5-024, scope=function, role=Verifies)
#[test]
fn a_one_mbyte_single_bank_part_has_one_bank() {
    assert_eq!(
        double_error_address(double(0x8_0010, false), 0, ONE_MBYTE),
        Some(0x0C08_0010)
    );
    assert_eq!(
        double_error_address(double(0x10, true), 0, ONE_MBYTE),
        None,
        "no bank 2"
    );
    assert_eq!(
        double_error_address(double(0x10_0000, false), 0, ONE_MBYTE),
        None,
        "an offset past one Mbyte"
    );
}

/// A flash size that the chip layer does not know gives no address.
/// @relation(SPH-PORT-108, SPH-CHIP-U5-024, scope=function, role=Verifies)
#[test]
fn an_unknown_flash_size_gives_no_address() {
    for size in [0, 512, 4096, 0xFFFF] {
        assert_eq!(
            double_error_address(double(0x10, false), OPTR_DUALBANK, size),
            None
        );
    }
}

/// A report gives an address only for a double error that the chip recorded: not with ECCC set, not
/// without ECCD, and not in the system flash.
/// @relation(SPH-PORT-108, SPH-CHIP-U5-024, scope=function, role=Verifies)
#[test]
fn only_a_recorded_double_error_in_the_main_flash_gives_an_address() {
    assert_eq!(
        double_error_address(0x4_0010, 0, TWO_MBYTES),
        None,
        "no ECCD"
    );
    assert_eq!(
        double_error_address(double(0x10, false) | ECCR_ECCC, 0, TWO_MBYTES),
        None,
        "ECCC set"
    );
    assert_eq!(
        double_error_address(double(0x10, false) | ECCR_SYSF_ECC, 0, TWO_MBYTES),
        None,
        "system flash"
    );
    assert_eq!(
        double_error_address(ECCR_ECCC | 0x10, 0, TWO_MBYTES),
        None,
        "a corrected error only"
    );
}

/// The clear word holds ECCD and ECCC as they were set, and no other bit, so that ECCIE keeps its
/// value and the address field is not written.
/// @relation(SPH-CHIP-U5-024, scope=function, role=Verifies)
#[test]
fn the_clear_word_holds_only_the_set_flags() {
    assert_eq!(eccr_clear(double(0x10, true)), ECCR_ECCD);
    assert_eq!(
        eccr_clear(ECCR_ECCD | ECCR_ECCC | 0x1F_FFF0),
        ECCR_ECCD | ECCR_ECCC
    );
    assert_eq!(eccr_clear(0x1F_FFF0), 0);
}

/// A flash error in the same report as a failure of HSE gives no address, so that the clock failure
/// commands the safe state.
/// @relation(SPH-PORT-108, SPH-CHIP-U5-024, scope=function, role=Verifies)
#[test]
fn a_clock_failure_in_the_same_report_gives_no_address() {
    let eccr = double(0x2000, false);
    assert_eq!(report_address(eccr, 0, TWO_MBYTES, 0), Some(0x0C00_2000));
    assert_eq!(
        report_address(eccr, 0, TWO_MBYTES, CIFR_CSSF),
        None,
        "a failure of HSE"
    );
    assert_eq!(
        report_address(eccr, 0, TWO_MBYTES, !CIFR_CSSF),
        Some(0x0C00_2000),
        "the other flags"
    );
}

/// FLASH_SIZE is the low half of its word; the high half does not change it.
/// @relation(SPH-PORT-108, SPH-CHIP-U5-024, scope=function, role=Verifies)
#[test]
fn the_flash_size_is_the_low_half_of_its_word() {
    assert_eq!(flash_size_of(0xFFFF_0800), TWO_MBYTES);
    assert_eq!(flash_size_of(0x0000_0400), ONE_MBYTE);
}
