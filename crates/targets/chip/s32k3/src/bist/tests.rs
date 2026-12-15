// @relation(SPH-CHIP-S32K3-049, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the check of the results of LBIST and MBIST.

use super::*;

/// The registers of section 54.9.1 and the error flags of ERR_STAT (section 54.9.6).
/// @relation(SPH-CHIP-S32K3-049, scope=function, role=Verifies)
#[test]
fn the_stcu_registers_are_those_of_the_reference_manual() {
    assert_eq!(STCU2, 0x403A_0000);
    assert_eq!(
        (
            STCU_ERR_STAT,
            STCU_LBSSW0,
            STCU_LBESW0,
            STCU_MBSSW0,
            STCU_MBESW0
        ),
        (0x24, 0x4C, 0x5C, 0x10C, 0x14C)
    );
    assert_eq!(
        ERR_STAT_ERRORS,
        (1 << 20) | (1 << 19) | (1 << 17) | (1 << 16) | (1 << 9) | (1 << 8),
        "LOCKESW, WDTOSW, ENGESW, INVPSW, UFSF and RFSF"
    );
}

/// The results after a reset with no run: each register at its reset value, zero.
const NO_RUN: BistResults = BistResults {
    lbesw: 0,
    lbssw: 0,
    mbesw: 0,
    mbssw: 0,
    err_stat: 0,
};

/// A reset with no run passes, and a run in which each BIST ended and passed passes; the status of a
/// BIST that did not end is not valid, so it does not count (section 54.1.17, SPH-CHIP-S32K3-049).
/// @relation(SPH-CHIP-S32K3-049, scope=function, role=Verifies)
#[test]
fn a_reset_with_no_run_and_a_run_that_passed_pass() {
    assert!(bist_passed(NO_RUN));
    let all = 0x7_FFFF;
    assert!(bist_passed(BistResults {
        lbesw: 1,
        lbssw: 1,
        mbesw: all,
        mbssw: all,
        err_stat: 0,
    }));
    assert!(
        bist_passed(BistResults {
            mbesw: 0b01,
            mbssw: 0b01,
            ..NO_RUN
        }),
        "MBIST 1 did not end, and its status does not count"
    );
}

/// A BIST that ended with the status of a failed execution fails, for LBIST and for each MBIST, and
/// each error flag of ERR_STAT fails (SPH-CHIP-S32K3-049).
/// @relation(SPH-CHIP-S32K3-049, scope=function, role=Verifies)
#[test]
fn a_failed_bist_or_an_error_of_the_run_fails() {
    assert!(!bist_passed(BistResults { lbesw: 1, ..NO_RUN }));
    for mbist in 0..19 {
        let all = 0x7_FFFF;
        assert!(
            !bist_passed(BistResults {
                mbesw: all,
                mbssw: all & !(1 << mbist),
                ..NO_RUN
            }),
            "MBIST {mbist}"
        );
    }
    for bit in 0..32 {
        let flag = 1_u32 << bit;
        if ERR_STAT_ERRORS & flag != 0 {
            assert!(
                !bist_passed(BistResults {
                    err_stat: flag,
                    ..NO_RUN
                }),
                "ERR_STAT bit {bit}"
            );
        }
    }
}
