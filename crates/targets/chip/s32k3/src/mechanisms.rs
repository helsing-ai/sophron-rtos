// @relation(SPH-PORT-112, SPH-PORT-115, SPH-CHIP-S32K3-039, SPH-CHIP-S32K3-043, SPH-CHIP-S32K3-046, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The hardware safety mechanisms of the S32K358 that the chip layer enables (SPH-PORT-112), with
//! the start-up test of each (SPH-PORT-113) and the time to the safe state and to EOUT
//! (SPH-PORT-115). Most mechanisms report through the FCCU: NCF\[0\] the lockstep pair, NCF\[1\] the
//! interconnect, NCF\[2\] the ECC of the RAM, the TCM and the caches, NCF\[3\] the flash, NCF\[4\] the
//! supplies (S32K3 reference manual, Table 296). The ERM also reports each non-correctable ECC error
//! (SPH-CHIP-S32K3-025). The clock monitors report through their own interrupt or a self-test step,
//! and reach EOUT through the safe state, which raises NCF\[7\] (SPH-CHIP-S32K3-043).

use crate::selftest::ERRORS_BOUND_US;
use hs_sophron_shim_core::{Mechanism, MechanismTest};

/// The bound on the time from the start of the FCCU alarm interrupt or the ERM interrupt to the start
/// of the safe-state operation of the chip layer, which drives the controlled pins first, in
/// microseconds (SPH-PORT-115): the exception entry, the trap path of the shim core and the call of
/// the safe state, at 240 MHz with the caches off. The default report of the chip layer reads no
/// register, and the shim core reads no record of the image table on the path (SPH-SHIM-025), so the
/// path depends on neither the mechanism nor the system. `just bench-s32k3` measures the path with
/// the cycle counter, and fails when it exceeds this bound.
pub const FAULT_PATH_BOUND_US: u32 = 20;

/// The longest time from the ALARM state of an enabled channel to the EOUT signal, in microseconds
/// (SPH-CHIP-S32K3-039): NCF_TO is 240 000 periods of FIRC, and FIRC is at least 45.6 MHz, 48 MHz
/// less 5 % (S32K3 data sheet, Table 42). 240 000 / 45.6 MHz is 5 263.2 µs.
pub const EOUT_BOUND_US: u32 = 5_264;

/// The longest time from the start of a fault interrupt that does not report through the FCCU to the
/// EOUT signal: the path to the safe-state operation, which raises NCF\[7\], then the alarm timeout
/// (SPH-CHIP-S32K3-043).
pub const SAFE_STATE_EOUT_BOUND_US: u32 = FAULT_PATH_BOUND_US.saturating_add(EOUT_BOUND_US);

/// The hardware safety mechanisms that the chip layer enables. The chip layer leaves the caches off,
/// so the ECC of the caches detects nothing, and the list does not state it.
pub const SAFETY_MECHANISMS: [Mechanism; 10] = [
    Mechanism {
        name: "the FCCU path of NCF[0] to NCF[4] and NCF[7]",
        faults: "a fault of the path from the root of a channel to its alarm interrupt and to EOUT",
        reaction: "the alarm interrupt commands the safe state; after the alarm timeout EOUT signals the fault, and the non-maskable interrupt of NCF[0] to NCF[4] commands the safe state when the alarm interrupt did not run (SPH-CHIP-S32K3-024, SPH-CHIP-S32K3-041)",
        test: MechanismTest::StartUp(
            "a fake fault with NCFF on each channel (SPH-CHIP-S32K3-026), and the software notification of DCMRWF1 on NCF[7] (SPH-CHIP-S32K3-044)",
        ),
        fault_path_us: FAULT_PATH_BOUND_US,
        pin_signal_us: Some(EOUT_BOUND_US),
    },
    Mechanism {
        name: "the lockstep comparator of CM7_0 and CM7_1",
        faults: "a difference between the results of CM7_0 and its checker CM7_1, and a lockup of the core",
        reaction: "FCCU NCF[0]: the alarm interrupt commands the safe state, and EOUT signals the fault (SPH-CHIP-S32K3-024)",
        test: MechanismTest::StartUp(
            "an error into the comparator through EIM_0 channel 16 (SPH-CHIP-S32K3-034)",
        ),
        fault_path_us: FAULT_PATH_BOUND_US,
        pin_signal_us: Some(EOUT_BOUND_US),
    },
    Mechanism {
        name: "the ECC of SRAM0, SRAM1 and SRAM2",
        faults: "a single-bit error and a double-bit error of a read",
        reaction: "a double-bit error raises the ERM interrupt and FCCU NCF[2], each of which commands the safe state; a single-bit error is counted for the step of the corrected errors (SPH-CHIP-S32K3-025)",
        test: MechanismTest::StartUp(
            "a single-bit and a double-bit error through EIM_2 channels 0 to 2 (SPH-CHIP-S32K3-035)",
        ),
        fault_path_us: FAULT_PATH_BOUND_US,
        pin_signal_us: Some(EOUT_BOUND_US),
    },
    Mechanism {
        name: "the ECC of the ITCM, the D0TCM and the D1TCM of CM7_0",
        faults: "a single-bit error and a double-bit error of a read",
        reaction: "a double-bit error raises the ERM interrupt and FCCU NCF[2], each of which commands the safe state; a single-bit error is counted for the step of the corrected errors (SPH-CHIP-S32K3-025)",
        test: MechanismTest::StartUp(
            "a single-bit and a double-bit error through EIM_0 channels 10 to 12 (SPH-CHIP-S32K3-036)",
        ),
        fault_path_us: FAULT_PATH_BOUND_US,
        pin_signal_us: Some(EOUT_BOUND_US),
    },
    Mechanism {
        name: "the ECC, the EDC after ECC and the address encode check of the flash",
        faults: "a single-bit and a double-bit error of a flash word, a wrong correction, and a read of a wrong address",
        reaction: "a double-bit error raises the ERM interrupt and FCCU NCF[3], each of which commands the safe state; a single-bit error is counted for the step of the corrected errors (SPH-CHIP-S32K3-025)",
        test: MechanismTest::None(
            "the ECC, EDC after ECC and address encode logic checks of the flash controller need code that runs from RAM with no other read of the flash (S32K3 reference manual, section 21.5.4), and the kernel image runs no code from RAM; a kernel image that does must add the test (SPH-PORT-113)",
        ),
        fault_path_us: FAULT_PATH_BOUND_US,
        pin_signal_us: Some(EOUT_BOUND_US),
    },
    Mechanism {
        name: "the end-to-end EDC checks and the XBIC monitors of the paths of core 0",
        faults: "an error of the address, the write data, the read data or the attributes of a transfer of core 0 on the crossbar",
        reaction: "FCCU NCF[1]: the alarm interrupt commands the safe state, and EOUT signals the fault (SPH-CHIP-S32K3-024, SPH-CHIP-S32K3-037)",
        test: MechanismTest::StartUp(
            "an error into the PRAM0, PRAM1, PRAM2 and TCM_PRAM gasket monitors through EIM_2, and into the transfers of core 0 through EIR of XBIC_0, XBIC_1 and XBIC_4 (SPH-CHIP-S32K3-038)",
        ),
        fault_path_us: FAULT_PATH_BOUND_US,
        pin_signal_us: Some(EOUT_BOUND_US),
    },
    Mechanism {
        name: "the end-to-end EDC checks and the XBIC monitors of the paths of the other bus masters",
        faults: "an error of a transfer of the eDMA, the HSE, the GMAC, the uSDHC, CM7_1 or CM7_2 on the crossbar",
        reaction: "FCCU NCF[1]: the alarm interrupt commands the safe state, and EOUT signals the fault (SPH-CHIP-S32K3-024, SPH-CHIP-S32K3-037)",
        test: MechanismTest::None(
            "an injection into a gasket or an XBIC raises an alarm only for a transfer of its bus master, and no other bus master runs before the first task",
        ),
        fault_path_us: FAULT_PATH_BOUND_US,
        pin_signal_us: Some(EOUT_BOUND_US),
    },
    Mechanism {
        name: "the go/no-go monitors of the supplies and the overvoltage monitor of the pads",
        faults: "a 1.1 V or 2.5 V supply of the PLL or of FXOSC that is not clean, and an overvoltage of a pad",
        reaction: "FCCU NCF[4]: the alarm interrupt commands the safe state, and EOUT and the non-maskable interrupt follow (SPH-CHIP-S32K3-024, SPH-CHIP-S32K3-041, SPH-CHIP-S32K3-042)",
        test: MechanismTest::None(
            "the kernel image cannot make a supply unclean or a pad overvoltage; the fake fault tests the path from the input of NCF[4] (SPH-CHIP-S32K3-026)",
        ),
        fault_path_us: FAULT_PATH_BOUND_US,
        pin_signal_us: Some(EOUT_BOUND_US),
    },
    Mechanism {
        name: "the clock monitor of FXOSC, CMU_0",
        faults: "a frequency of FXOSC outside the thresholds of CMU_0 against FIRC",
        reaction: "the interrupt of CMU_0 commands the safe state, and the step of the clock monitors fails (SPH-CHIP-S32K3-045, SPH-CHIP-S32K3-046)",
        test: MechanismTest::StartUp(
            "a run with a high threshold below the count of FXOSC and a run with a low threshold above it (SPH-CHIP-S32K3-048)",
        ),
        fault_path_us: FAULT_PATH_BOUND_US,
        pin_signal_us: Some(SAFE_STATE_EOUT_BOUND_US),
    },
    // CMU_3 and CMU_4 raise no interrupt: their only reaction is a destructive reset, which the safe
    // state does not command (SPH-CHIP-S32K3-010). The fault path is the bound of the step that reads
    // them; the self-test interval comes before it, and the policy of the self-test task after it
    // (SPH-AC-054).
    Mechanism {
        name: "the clock monitors of CORE_CLK and AIPS_PLAT_CLK, CMU_3 and CMU_4",
        faults: "a frequency of the PLL against FXOSC, or of FIRC against the PLL, outside the thresholds of CMU_3 or CMU_4",
        reaction: "the step of the clock monitors fails, and the self-test task gives the failure to its policy (SPH-CHIP-S32K3-046, SPH-SHIM-060)",
        test: MechanismTest::StartUp(
            "a run with a high threshold below the count of the clock and a run with a low threshold above it (SPH-CHIP-S32K3-048)",
        ),
        fault_path_us: ERRORS_BOUND_US,
        pin_signal_us: None,
    },
];

#[cfg(test)]
mod tests;
