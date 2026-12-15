// @relation(SPH-CHIP-S32K3-049, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The results of a run of LBIST and MBIST before the image (S32K3 reference manual, chapter 54;
//! SPH-CHIP-S32K3-049). A run ends with a functional reset, and STCU2 keeps the end flag and the
//! status of each BIST over that reset (section 54.1.2). The chip layer reads them before the first
//! task. After a reset with no run, each register holds zero, so the check passes. The values and the
//! decision are here for the host tests; the register access is in the target build.

/// The base of STCU2 (section 54.9.1).
pub const STCU2: usize = 0x403A_0000;
/// ERR_STAT: the errors of the online run (section 54.9.6).
pub const STCU_ERR_STAT: usize = 0x24;
/// LBSSW0: the status of each LBIST, 1 for a successful execution (section 54.9.8).
pub const STCU_LBSSW0: usize = 0x4C;
/// LBESW0: the end flag of each LBIST, 1 for an execution that finished (section 54.9.9).
pub const STCU_LBESW0: usize = 0x5C;
/// MBSSW0: the status of MBIST 0 to 18, 1 for a successful execution (section 54.9.11).
pub const STCU_MBSSW0: usize = 0x10C;
/// MBESW0: the end flag of MBIST 0 to 18, 1 for an execution that finished (section 54.9.12).
pub const STCU_MBESW0: usize = 0x14C;
/// The error flags of ERR_STAT: LOCKESW (bit 20), a loss of PLL lock during the run; WDTOSW (bit 19),
/// a run that the BIST watchdog stopped; ENGESW (bit 17), an invalid engine execution; INVPSW (bit
/// 16), an invalid list of BISTs; UFSF (bit 9) and RFSF (bit 8), the unrecoverable and the recoverable
/// faults of STCU2.
pub const ERR_STAT_ERRORS: u32 =
    (1 << 20) | (1 << 19) | (1 << 17) | (1 << 16) | (1 << 9) | (1 << 8);

/// The registers of STCU2 that tell the result of a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BistResults {
    /// LBESW0.
    pub lbesw: u32,
    /// LBSSW0.
    pub lbssw: u32,
    /// MBESW0.
    pub mbesw: u32,
    /// MBSSW0.
    pub mbssw: u32,
    /// ERR_STAT.
    pub err_stat: u32,
}

/// Tells whether each BIST whose end flag is set has the status of a successful execution, and
/// ERR_STAT holds no error flag (SPH-CHIP-S32K3-049). The status of a BIST that did not end is not
/// valid, so it does not count (section 54.1.17).
pub const fn bist_passed(results: BistResults) -> bool {
    let lbist_failed = results.lbesw & !results.lbssw;
    let mbist_failed = results.mbesw & !results.mbssw;
    lbist_failed == 0 && mbist_failed == 0 && results.err_stat & ERR_STAT_ERRORS == 0
}

#[cfg(test)]
mod tests;
