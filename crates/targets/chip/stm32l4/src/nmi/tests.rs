// @relation(SPH-CHIP-L4-035, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

/// A double error at offset 0x9008 of the bank.
const DOUBLE_ERROR: u32 = ECCR_ECCD | 0x9008;

/// A double error gives its address in the main flash memory (SPH-CHIP-L4-035).
/// @relation(SPH-CHIP-L4-035, scope=function, role=Verifies)
#[test]
fn a_double_error_gives_its_flash_address() {
    assert_eq!(report_address(DOUBLE_ERROR, 0, 0), Some(0x0800_9008));
    assert_eq!(
        report_address(ECCR_ECCD | ECCR_ADDR_ECC, 0, 0),
        Some(0x0807_FFFF),
        "the highest offset"
    );
}

/// A report gives no address when the chip did not record the address for this error: no double
/// error, a corrected error that holds the address, or an error in the system flash (SPH-CHIP-L4-035).
/// @relation(SPH-CHIP-L4-035, scope=function, role=Verifies)
#[test]
fn a_report_with_no_recorded_double_error_gives_no_address() {
    assert_eq!(report_address(0, 0, 0), None, "no flag");
    assert_eq!(
        report_address(0x9008, 0, 0),
        None,
        "an address with no flag"
    );
    assert_eq!(
        report_address(ECCR_ECCC | 0x9008, 0, 0),
        None,
        "a corrected error"
    );
    assert_eq!(
        report_address(DOUBLE_ERROR | ECCR_ECCC, 0, 0),
        None,
        "a double error while the address of a corrected error is held"
    );
    assert_eq!(
        report_address(DOUBLE_ERROR | ECCR_SYSF_ECC, 0, 0),
        None,
        "the system flash"
    );
}

/// A failure of the HSE or a parity error of SRAM2 in the same interrupt gives no address, so the
/// interrupt commands the safe state (SPH-CHIP-L4-035).
/// @relation(SPH-CHIP-L4-035, scope=function, role=Verifies)
#[test]
fn another_cause_of_the_interrupt_gives_no_address() {
    assert_eq!(
        report_address(DOUBLE_ERROR, CIFR_CSSF, 0),
        None,
        "HSE failure"
    );
    assert_eq!(
        report_address(DOUBLE_ERROR, 0, CFGR2_SPF),
        None,
        "SRAM2 parity"
    );
    assert_eq!(report_address(0, CIFR_CSSF, CFGR2_SPF), None);
}

/// The clear word writes 1 to each set error flag and keeps ECCIE, and writes no other bit
/// (SPH-CHIP-L4-035).
/// @relation(SPH-CHIP-L4-035, scope=function, role=Verifies)
#[test]
fn the_clear_word_clears_the_flags_and_keeps_eccie() {
    let eccr = ECCR_ECCD | ECCR_ECCC | ECCR_ECCIE | ECCR_SYSF_ECC | 0x9008;
    assert_eq!(eccr_clear(eccr), ECCR_ECCD | ECCR_ECCC | ECCR_ECCIE);
    assert_eq!(eccr_clear(DOUBLE_ERROR), ECCR_ECCD);
    assert_eq!(eccr_clear(0), 0);
}
