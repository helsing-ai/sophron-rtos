// @relation(SPH-CHIP-S32K3-031, SPH-CHIP-S32K3-033, SPH-CHIP-S32K3-037, SPH-CHIP-S32K3-040, SPH-CHIP-S32K3-042, SPH-CHIP-S32K3-052, SPH-PORT-114, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The configuration checks of the hardware safety mechanisms of the S32K358 (SPH-PORT-114): the
//! mode of the lockstep pair that the device configuration selects (SPH-CHIP-S32K3-031), the enable
//! and the read-back of the end-to-end EDC checks of the interconnect (SPH-CHIP-S32K3-037), the
//! read-back of the ERM (SPH-CHIP-S32K3-033), and the FCCU monitoring of the TCMs, the supplies and
//! the software notification in DCM_GPR (SPH-CHIP-S32K3-040, SPH-CHIP-S32K3-042), and the order of
//! the start-up steps up to the configuration of the FCCU (SPH-CHIP-S32K3-052). The values and the
//! decisions are here for the host tests; the register access is in the target build.

use crate::faults::erm_control;

/// The number of each start-up check of the hardware safety mechanisms. The chip layer writes the
/// number of the first check that fails to a word that a debugger reads, before it commands the safe
/// state, so that a bench run tells which mechanism failed. Zero means that no check failed.
pub const FAILED_CHECK_NONE: u32 = 0;
/// The lockstep mode (SPH-CHIP-S32K3-031).
pub const CHECK_LOCKSTEP_MODE: u32 = 1;
/// The enable and the read-back of the ERM (SPH-CHIP-S32K3-025, SPH-CHIP-S32K3-033).
pub const CHECK_ERM: u32 = 2;
/// The configuration of the FCCU and its fake faults (SPH-CHIP-S32K3-024, SPH-CHIP-S32K3-026).
pub const CHECK_FCCU: u32 = 3;
/// The clocks of EIM_0 and EIM_2.
pub const CHECK_EIM_CLOCK: u32 = 4;
/// The lockstep comparator test (SPH-CHIP-S32K3-034).
pub const CHECK_LOCKSTEP_COMPARATOR: u32 = 5;
/// The SRAM ECC test (SPH-CHIP-S32K3-035).
pub const CHECK_SRAM_ECC: u32 = 6;
/// The ITCM ECC test (SPH-CHIP-S32K3-036).
pub const CHECK_ITCM_ECC: u32 = 7;
/// The D0TCM and D1TCM ECC test (SPH-CHIP-S32K3-036).
pub const CHECK_DTCM_ECC: u32 = 8;
/// The enable and the read-back of the end-to-end EDC checks, and no report after the enable
/// (SPH-CHIP-S32K3-037).
pub const CHECK_INTERCONNECT_ENABLE: u32 = 9;
/// The read-back of the FCCU after its lock (SPH-CHIP-S32K3-032).
pub const CHECK_FCCU_READ_BACK: u32 = 10;
/// The FCCU monitoring of the TCM of CM7_0 (SPH-CHIP-S32K3-040).
pub const CHECK_TCM_MONITORING: u32 = 11;
/// The gasket and XBIC tests of the paths of core 0 (SPH-CHIP-S32K3-038).
pub const CHECK_INTERCONNECT: u32 = 12;
/// The FCCU monitoring of the supplies and of the software notification (SPH-CHIP-S32K3-042).
pub const CHECK_FAULT_MONITORING: u32 = 13;
/// The test of the software notification (SPH-CHIP-S32K3-044).
pub const CHECK_SOFTWARE_NOTIFICATION: u32 = 14;
/// The clock of the clock monitors, their tests and their start (SPH-CHIP-S32K3-045,
/// SPH-CHIP-S32K3-048).
pub const CHECK_CLOCK_MONITORS: u32 = 15;
/// The results of a run of LBIST and MBIST before the image (SPH-CHIP-S32K3-049).
pub const CHECK_BIST_RESULTS: u32 = 16;
/// The MSCR values of the EOUT pads, the levels that the FCCU drives and the levels of the pads,
/// after the lock of the FCCU and the preparation of the peripherals (SPH-CHIP-S32K3-051).
pub const CHECK_EOUT_PADS: u32 = 17;

/// DCMRWD4 of DCM_GPR: the enables of the fault monitoring at the FCCU of the TCMs, the caches, the
/// flash, the PRAM and other sources (section 38.2.34).
pub const DCMRWD4: usize = 0x50C;
/// DCMRWD4.CM7_0_ITCM_ECC_ERR_EN (bit 2): an uncorrectable ECC error of the ITCM of CM7_0 reaches
/// FCCU NCF\[2\].
pub const CM7_0_ITCM_ECC_ERR_EN: u32 = 1 << 2;
/// DCMRWD4.CM7_0_DTCM0_ECC_ERR_EN (bit 3): the same for block 0 of the DTCM of CM7_0.
pub const CM7_0_DTCM0_ECC_ERR_EN: u32 = 1 << 3;
/// DCMRWD4.CM7_0_DTCM1_ECC_ERR_EN (bit 4): the same for block 1 of the DTCM of CM7_0.
pub const CM7_0_DTCM1_ECC_ERR_EN: u32 = 1 << 4;
/// The FCCU monitoring of each TCM of CM7_0 (SPH-CHIP-S32K3-040).
pub const CM7_0_TCM_MONITORING: u32 =
    CM7_0_ITCM_ECC_ERR_EN | CM7_0_DTCM0_ECC_ERR_EN | CM7_0_DTCM1_ECC_ERR_EN;

/// Gives the value of DCMRWD4 with the FCCU monitoring of each TCM of CM7_0 on, and each other bit as
/// it was (SPH-CHIP-S32K3-040). The monitoring of the TCMs of CM7_1 and CM7_2, which run no code of
/// the system, stays as the boot left it.
pub const fn with_tcm_monitoring(dcmrwd4: u32) -> u32 {
    dcmrwd4 | CM7_0_TCM_MONITORING
}

/// Tells whether a value of DCMRWD4 holds the FCCU monitoring of each TCM of CM7_0
/// (SPH-CHIP-S32K3-040).
pub const fn tcm_monitoring_holds(dcmrwd4: u32) -> bool {
    dcmrwd4 & CM7_0_TCM_MONITORING == CM7_0_TCM_MONITORING
}

/// DCMRWD4.VDD1P1_GNG_ERR_EN (bit 26) and VDD2P5_GNG_ERR_EN (bit 27): the go/no-go indicators of the
/// double-bond supplies of the PLL and of FXOSC reach FCCU NCF\[4\] (section 38.2.34).
pub const DCMRWD4_SUPPLY_MONITORING: u32 = (1 << 26) | (1 << 27);
/// DCMRWD5 of DCM_GPR: the enables of the fault monitoring of the caches, the read data paths, the
/// debug activation and the software NCFs (section 38.2.35).
pub const DCMRWD5: usize = 0x510;
/// DCMRWD5.SW_NCF_0_EN (bit 5): software NCF 0, DCMRWF1.FCCU_SW_NCF0, reaches FCCU NCF\[7\].
pub const SW_NCF_0_EN: u32 = 1 << 5;
/// DCMRWD15 of DCM_GPR: the enables of the gasket alarms of the AHBS ports and of the triple-bond
/// supplies (section 38.2.43).
pub const DCMRWD15: usize = 0x538;
/// DCMRWD15.VDD1P1_GNG2_ERR_EN (bit 11) and VDD2P5_GNG2_ERR_EN (bit 12): the go/no-go indicators of the
/// triple-bond supplies of the PLL and of FXOSC reach FCCU NCF\[4\].
pub const DCMRWD15_SUPPLY_MONITORING: u32 = (1 << 11) | (1 << 12);

/// The enables of the FCCU monitoring of the supplies and of the software notification, as the
/// offset of each register of DCM_GPR and its bits (SPH-CHIP-S32K3-042). The reset value of each bit
/// is 1, and the chip layer sets them, because the boot can leave a bit of this kind clear
/// (SPH-CHIP-S32K3-040).
pub const FAULT_MONITORING: [(usize, u32); 3] = [
    (DCMRWD4, DCMRWD4_SUPPLY_MONITORING),
    (DCMRWD5, SW_NCF_0_EN),
    (DCMRWD15, DCMRWD15_SUPPLY_MONITORING),
];

/// Tells whether a value of a register of DCM_GPR holds each enable of `bits` (SPH-CHIP-S32K3-042).
pub const fn monitoring_holds(value: u32, bits: u32) -> bool {
    value & bits == bits
}

/// The base of DCM_GPR (section 38.2).
pub const DCM_GPR: usize = 0x402A_C000;
/// DCMROF19: the lockstep mode, the status of the flash scan and the EOUT pads, which the device
/// configuration loads at the end of the reset sequence (section 38.2.27).
pub const DCMROF19: usize = 0x348;
/// DCMROF19.LOCKSTEP_EN (bit 29): CM7_0 and CM7_1 run in lockstep.
pub const LOCKSTEP_EN: u32 = 1 << 29;

/// Tells whether a value of DCMROF19 shows the lockstep operation of CM7_0 and CM7_1
/// (SPH-CHIP-S32K3-031).
pub const fn lockstep_enabled(dcmrof19: u32) -> bool {
    dcmrof19 & LOCKSTEP_EN != 0
}

/// The base of the MSCM (section 7.6.3.1).
pub const MSCM: usize = 0x4026_0000;
/// ENEDC and ENEDC1: the enables of the end-to-end EDC checks of the interconnect (sections
/// 7.6.3.41 and 7.6.3.42). Both reset to zero.
pub const ENEDC: usize = 0x600;
/// ENEDC1.
pub const ENEDC1: usize = 0x604;

/// ENEDC.CM7_0_AHBM (bit 0): the read data check of the AHBM path of CM7_0.
pub const ENEDC_CM7_0_AHBM: u32 = 1 << 0;
/// ENEDC.CM7_0_AHBP (bit 1): the read data check of the AHBP path of CM7_0.
pub const ENEDC_CM7_0_AHBP: u32 = 1 << 1;
/// ENEDC.EDMA (bit 2): the read data check of the eDMA path.
pub const ENEDC_EDMA: u32 = 1 << 2;
/// ENEDC.HSE (bit 4): the read data check of the HSE_B path.
pub const ENEDC_HSE: u32 = 1 << 4;
/// ENEDC.ENET (bit 5): the read data check of the GMAC path.
pub const ENEDC_ENET: u32 = 1 << 5;
/// ENEDC.CM7_1_AHBM (bit 6): the read data check of the AHBM path of CM7_1.
pub const ENEDC_CM7_1_AHBM: u32 = 1 << 6;
/// ENEDC.CM7_1_AHBP (bit 7): the read data check of the AHBP path of CM7_1.
pub const ENEDC_CM7_1_AHBP: u32 = 1 << 7;
/// ENEDC.PF0_P0_ACHK (bit 9): the address check of port 0 of flash controller 0.
pub const ENEDC_PF0_P0: u32 = 1 << 9;
/// ENEDC.PF0_P1_ACHK (bit 10): the address check of port 1 of flash controller 0.
pub const ENEDC_PF0_P1: u32 = 1 << 10;
/// ENEDC.PF1_P0_ACHK (bit 11): the address check of port 0 of flash controller 1.
pub const ENEDC_PF1_P0: u32 = 1 << 11;
/// ENEDC.PRAM0 (bit 12) and ADD_PRAM0 (bit 13): the write data and the address checks of PRAM0.
pub const ENEDC_PRAM0: u32 = (1 << 12) | (1 << 13);
/// ENEDC.PRAM1 (bit 14) and ADD_PRAM1 (bit 15): the write data and the address checks of PRAM1.
pub const ENEDC_PRAM1: u32 = (1 << 14) | (1 << 15);
/// ENEDC.ADD_TCM_BACKDOOR (bit 17): the address check of the TCM backdoor path, on the S32K358 only
/// (section 7.1.4.1, Table 36).
pub const ENEDC_ADD_TCM_BACKDOOR: u32 = 1 << 17;
/// ENEDC.QSPI (bit 18) and ADD_QSPI (bit 19): the write data and the address checks of the QuadSPI
/// path.
pub const ENEDC_QSPI: u32 = (1 << 18) | (1 << 19);
/// ENEDC.AIPS0 (bit 20) and ADD_AIPS0 (bit 21): the write data and the address checks of AIPS_0.
pub const ENEDC_AIPS0: u32 = (1 << 20) | (1 << 21);
/// ENEDC.AIPS1 (bit 22) and ADD_AIPS1 (bit 23): the write data and the address checks of AIPS_1.
pub const ENEDC_AIPS1: u32 = (1 << 22) | (1 << 23);
/// ENEDC.AIPS2 (bit 24) and ADD_AIPS2 (bit 25): the write data and the address checks of AIPS_2.
pub const ENEDC_AIPS2: u32 = (1 << 24) | (1 << 25);
/// ENEDC.CM7_0_TCM (bit 26) and ADD_CM7_0_TCM (bit 27): the write data and the address checks of the
/// TCM backdoor path of CM7_0.
pub const ENEDC_CM7_0_TCM: u32 = (1 << 26) | (1 << 27);
/// ENEDC.CM7_1_TCM (bit 28) and ADD_CM7_1_TCM (bit 29): the write data and the address checks of the
/// TCM backdoor path of CM7_1.
pub const ENEDC_CM7_1_TCM: u32 = (1 << 28) | (1 << 29);

/// ENEDC1.CM7_2_AHBM (bit 2): the read data check of the AHBM path of CM7_2.
pub const ENEDC1_CM7_2_AHBM: u32 = 1 << 2;
/// ENEDC1.CM7_2_AHBP (bit 3): the read data check of the AHBP path of CM7_2.
pub const ENEDC1_CM7_2_AHBP: u32 = 1 << 3;
/// ENEDC1.PF1_P1_ACHK (bit 4): the address check of port 1 of flash controller 1.
pub const ENEDC1_PF1_P1: u32 = 1 << 4;
/// ENEDC1.EDMA_S0 (bit 5) and EDMA_S1 (bit 6): the address checks of the two eDMA target paths.
pub const ENEDC1_EDMA: u32 = (1 << 5) | (1 << 6);
/// ENEDC1.EN_PRAM2 (bit 10) and ADD_EN_PRAM2 (bit 11): the write data and the address checks of
/// PRAM2.
pub const ENEDC1_PRAM2: u32 = (1 << 10) | (1 << 11);
/// ENEDC1.CM7_2_TCM (bit 14) and ADD_CM7_2_TCM (bit 15): the write data and the address checks of
/// the TCM backdoor path of CM7_2.
pub const ENEDC1_CM7_2_TCM: u32 = (1 << 14) | (1 << 15);
/// ENEDC1.USDHC (bit 16): the read data check of the uSDHC path, on the S32K358 only (section
/// 7.1.4.1, Table 37).
pub const ENEDC1_USDHC: u32 = 1 << 16;

/// The value of ENEDC: each check of a path that the S32K358 has (SPH-CHIP-S32K3-037).
pub const ENEDC_VALUE: u32 = ENEDC_CM7_0_AHBM
    | ENEDC_CM7_0_AHBP
    | ENEDC_EDMA
    | ENEDC_HSE
    | ENEDC_ENET
    | ENEDC_CM7_1_AHBM
    | ENEDC_CM7_1_AHBP
    | ENEDC_PF0_P0
    | ENEDC_PF0_P1
    | ENEDC_PF1_P0
    | ENEDC_PRAM0
    | ENEDC_PRAM1
    | ENEDC_ADD_TCM_BACKDOOR
    | ENEDC_QSPI
    | ENEDC_AIPS0
    | ENEDC_AIPS1
    | ENEDC_AIPS2
    | ENEDC_CM7_0_TCM
    | ENEDC_CM7_1_TCM;

/// The value of ENEDC1: each check of a path that the S32K358 has. Bits 12, 13 and 17 to 24 are
/// reserved on the S32K358 (section 7.1.4, Table 35); bit 7 checks ENET1 and bits 27 and 28 check
/// PRAM3, which the S32K358 does not have (SPH-CHIP-S32K3-037).
pub const ENEDC1_VALUE: u32 = ENEDC1_CM7_2_AHBM
    | ENEDC1_CM7_2_AHBP
    | ENEDC1_PF1_P1
    | ENEDC1_EDMA
    | ENEDC1_PRAM2
    | ENEDC1_CM7_2_TCM
    | ENEDC1_USDHC;

/// Tells whether ENEDC and ENEDC1 hold the values that the chip layer wrote (SPH-CHIP-S32K3-037). A
/// field that the chip does not implement reads zero, so a value of a field with no path fails the
/// check.
pub const fn interconnect_checks_hold(enedc: u32, enedc1: u32) -> bool {
    enedc == ENEDC_VALUE && enedc1 == ENEDC1_VALUE
}

/// Tells whether control register `register` of an ERM holds the value that the chip layer wrote for
/// its enabled channels `channels` (SPH-CHIP-S32K3-033).
pub const fn erm_control_holds(cr: u32, channels: &[u8], register: usize) -> bool {
    cr == erm_control(channels, register)
}

/// The start-up steps of the chip layer up to the configuration of the FCCU. The target build gives
/// each step its register access, and records the number of each check that fails.
pub trait StartUpSteps {
    /// Checks the results of a run of LBIST and MBIST before the image (SPH-CHIP-S32K3-049).
    fn bist_passed(&mut self) -> bool;
    /// Checks the lockstep mode (SPH-CHIP-S32K3-031).
    fn lockstep_enabled(&mut self) -> bool;
    /// Enables ERM_0 and ERM_1 and reads them back (SPH-CHIP-S32K3-033).
    fn erm_holds(&mut self) -> bool;
    /// Sets the FCCU monitoring of the TCMs and reads it back (SPH-CHIP-S32K3-040).
    fn tcm_monitoring_holds(&mut self) -> bool;
    /// Sets the FCCU monitoring of the supplies and of the software notification and reads it back
    /// (SPH-CHIP-S32K3-042).
    fn fault_monitoring_holds(&mut self) -> bool;
    /// Selects FCCU_ERR0 and FCCU_ERR1 on the EOUT pads of the board (SPH-CHIP-S32K3-050).
    fn select_eout_pads(&mut self);
    /// Configures, tests, locks and reads back the FCCU, and tells whether each step passed
    /// (SPH-CHIP-S32K3-024, SPH-CHIP-S32K3-026, SPH-CHIP-S32K3-027, SPH-CHIP-S32K3-032).
    fn configure_fccu(&mut self) -> bool;
}

/// Runs the start-up steps up to the configuration of the FCCU in their order, and tells whether each
/// check passed. A check that fails does not stop the steps that follow it, because the safe state
/// that the caller then commands reaches EOUT only through the enables and the configured FCCU
/// (SPH-CHIP-S32K3-052). The ERM comes before the FCCU, whose mechanism tests read its flags and
/// counts.
pub fn run_start_up_checks<S: StartUpSteps>(steps: &mut S) -> bool {
    let bist = steps.bist_passed();
    let lockstep = steps.lockstep_enabled();
    let erm = steps.erm_holds();
    let tcm = steps.tcm_monitoring_holds();
    let monitoring = steps.fault_monitoring_holds();
    steps.select_eout_pads();
    let fccu = steps.configure_fccu();
    let checks_passed = bist && lockstep && erm && tcm;
    let fccu_configured = monitoring && fccu;
    checks_passed && fccu_configured
}

#[cfg(test)]
mod tests;
