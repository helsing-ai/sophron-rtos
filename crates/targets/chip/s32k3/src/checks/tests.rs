// @relation(SPH-CHIP-S32K3-031, SPH-CHIP-S32K3-033, SPH-CHIP-S32K3-037, SPH-CHIP-S32K3-040, SPH-CHIP-S32K3-042, SPH-CHIP-S32K3-052, SPH-PORT-113, SPH-PORT-114, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the configuration checks of the hardware safety mechanisms.

use super::*;
use crate::faults::{ERM_CHANNELS, ERM_CR, erm_control};

/// Each check has its own number, and no check has the number that means no failure.
/// @relation(SPH-PORT-113, SPH-PORT-114, scope=function, role=Verifies)
#[test]
fn each_check_has_its_own_number() {
    let mut numbers = vec![
        CHECK_LOCKSTEP_MODE,
        CHECK_ERM,
        CHECK_FCCU,
        CHECK_EIM_CLOCK,
        CHECK_LOCKSTEP_COMPARATOR,
        CHECK_SRAM_ECC,
        CHECK_ITCM_ECC,
        CHECK_DTCM_ECC,
        CHECK_INTERCONNECT_ENABLE,
        CHECK_FCCU_READ_BACK,
        CHECK_TCM_MONITORING,
        CHECK_INTERCONNECT,
        CHECK_FAULT_MONITORING,
        CHECK_SOFTWARE_NOTIFICATION,
        CHECK_CLOCK_MONITORS,
        CHECK_BIST_RESULTS,
        CHECK_EOUT_PADS,
    ];
    assert!(!numbers.contains(&FAILED_CHECK_NONE));
    let count = numbers.len();
    numbers.sort_unstable();
    numbers.dedup();
    assert_eq!(numbers.len(), count);
}

/// LOCKSTEP_EN is bit 29 of DCMROF19 at offset 0x348 of DCM_GPR (section 38.2.27). The check needs
/// the bit and ignores the others, which report the flash scan and the EOUT pads.
/// @relation(SPH-CHIP-S32K3-031, scope=function, role=Verifies)
#[test]
fn the_lockstep_check_needs_lockstep_en() {
    assert_eq!(
        (DCM_GPR, DCMROF19, LOCKSTEP_EN),
        (0x402A_C000, 0x348, 1 << 29)
    );
    let dcm_done = 1 << 30;
    let eout_dedicated = 1 << 31;
    for others in [0, dcm_done, eout_dedicated, dcm_done | eout_dedicated] {
        assert!(lockstep_enabled(others | LOCKSTEP_EN), "{others:#x}");
        assert!(!lockstep_enabled(others), "decoupled: {others:#x}");
    }
}

/// The enable values set each field of a path of the S32K358, and no reserved field (sections
/// 7.6.3.41, 7.6.3.42 and 7.1.4).
/// @relation(SPH-CHIP-S32K3-037, scope=function, role=Verifies)
#[test]
fn the_interconnect_checks_set_each_field_of_the_s32k358() {
    assert_eq!((MSCM, ENEDC, ENEDC1), (0x4026_0000, 0x600, 0x604));
    assert_eq!(ENEDC_VALUE, 0x3FFE_FEF7);
    assert_eq!(ENEDC1_VALUE, 0x0001_CC7C);
    let enedc_reserved = (1 << 3) | (1 << 8) | (1 << 16) | (1 << 30) | (1 << 31);
    assert_eq!(ENEDC_VALUE & enedc_reserved, 0);
    // ENEDC1: bits 1:0, 9:8 and 31:29 are reserved; bits 12, 13 and 17 to 24 are reserved on the
    // S32K358 (Table 35); bit 7 checks ENET1 and bits 27 and 28 check PRAM3, which the S32K358 does
    // not have.
    let enedc1_absent = 0b11 | (0b11 << 8) | (0b11 << 12) | (0xFF << 17) | (1 << 7) | (0b11 << 27);
    assert_eq!(ENEDC1_VALUE & enedc1_absent, 0);
    assert_ne!(ENEDC_VALUE & ENEDC_ADD_TCM_BACKDOOR, 0, "Table 36");
    assert_ne!(ENEDC1_VALUE & ENEDC1_USDHC, 0, "Table 37");
}

/// The read-back holds only with both values exactly as written (SPH-CHIP-S32K3-037).
/// @relation(SPH-CHIP-S32K3-037, SPH-PORT-114, scope=function, role=Verifies)
#[test]
fn the_interconnect_read_back_refuses_each_changed_bit() {
    assert!(interconnect_checks_hold(ENEDC_VALUE, ENEDC1_VALUE));
    for bit in 0..32 {
        let flip = 1_u32 << bit;
        assert!(
            !interconnect_checks_hold(ENEDC_VALUE ^ flip, ENEDC1_VALUE),
            "ENEDC {bit}"
        );
        assert!(
            !interconnect_checks_hold(ENEDC_VALUE, ENEDC1_VALUE ^ flip),
            "ENEDC1 {bit}"
        );
    }
}

/// The TCM monitoring sets bits 2 to 4 of DCMRWD4 at offset 0x50C (section 38.2.34) and keeps each
/// other bit; the value that the FRDM-A-S32K358 holds when the image starts, 0xFFFF_FF03, then holds
/// the monitoring of each TCM of CM7_0, and those of CM7_1 stay clear (SPH-CHIP-S32K3-040).
/// @relation(SPH-CHIP-S32K3-040, scope=function, role=Verifies)
#[test]
fn the_tcm_monitoring_sets_the_tcms_of_cm7_0_only() {
    assert_eq!(DCMRWD4, 0x50C);
    assert_eq!(CM7_0_TCM_MONITORING, 0b1_1100);
    let at_start = 0xFFFF_FF03;
    assert!(
        !tcm_monitoring_holds(at_start),
        "the value of the FRDM-A-S32K358 at the start"
    );
    let after = with_tcm_monitoring(at_start);
    assert_eq!(after, 0xFFFF_FF1F);
    assert!(tcm_monitoring_holds(after));
    assert_eq!(
        after & (0b111 << 5),
        0,
        "the TCMs of CM7_1 stay unmonitored"
    );
    for bit in [2, 3, 4] {
        assert!(!tcm_monitoring_holds(after & !(1 << bit)), "bit {bit}");
    }
}

/// Tells whether the read-back of `bits` refuses each value in which one of them is clear.
fn refuses_each_clear_bit(bits: u32) -> bool {
    (0..32)
        .filter(|bit| bits & (1 << bit) != 0)
        .all(|bit| !monitoring_holds(!(1 << bit), bits))
}

/// The fault monitoring sets the go/no-go enables of the supplies in DCMRWD4 (bits 26 and 27) and in
/// DCMRWD15 (bits 11 and 12), and the enable of software NCF 0 in DCMRWD5 (bit 5) (sections 38.2.34,
/// 38.2.35 and 38.2.43). The read-back refuses a value with one of those bits clear, and ignores the
/// other bits (SPH-CHIP-S32K3-042).
/// @relation(SPH-CHIP-S32K3-042, SPH-PORT-114, scope=function, role=Verifies)
#[test]
fn the_fault_monitoring_sets_the_supplies_and_the_software_notification() {
    assert_eq!((DCMRWD5, DCMRWD15), (0x510, 0x538));
    assert_eq!(
        FAULT_MONITORING,
        [
            (DCMRWD4, (1 << 27) | (1 << 26)),
            (DCMRWD5, 1 << 5),
            (DCMRWD15, (1 << 12) | (1 << 11)),
        ]
    );
    for (offset, bits) in FAULT_MONITORING {
        assert!(monitoring_holds(bits, bits), "{offset:#x}");
        assert!(monitoring_holds(u32::MAX, bits), "{offset:#x}");
        assert!(refuses_each_clear_bit(bits), "{offset:#x}");
    }
    assert_eq!(
        DCMRWD4_SUPPLY_MONITORING & CM7_0_TCM_MONITORING,
        0,
        "apart from the TCM monitoring"
    );
    assert!(
        monitoring_holds(0xFFFF_FF03, DCMRWD4_SUPPLY_MONITORING),
        "the value of DCMRWD4 of the FRDM-A-S32K358 at the start"
    );
}

/// A model of the start-up steps up to the FCCU: it records each step, and the check that `fails`
/// names gives false.
struct StartUp {
    fails: &'static str,
    order: Vec<&'static str>,
}

impl StartUp {
    fn failing(fails: &'static str) -> Self {
        Self {
            fails,
            order: Vec::new(),
        }
    }

    fn step(&mut self, name: &'static str) -> bool {
        self.order.push(name);
        name != self.fails
    }
}

impl StartUpSteps for StartUp {
    fn bist_passed(&mut self) -> bool {
        self.step("bist")
    }

    fn lockstep_enabled(&mut self) -> bool {
        self.step("lockstep")
    }

    fn erm_holds(&mut self) -> bool {
        self.step("erm")
    }

    fn tcm_monitoring_holds(&mut self) -> bool {
        self.step("tcm")
    }

    fn fault_monitoring_holds(&mut self) -> bool {
        self.step("monitoring")
    }

    fn select_eout_pads(&mut self) {
        self.order.push("pads");
    }

    fn configure_fccu(&mut self) -> bool {
        self.step("fccu")
    }
}

/// The order of the start-up steps up to the FCCU.
const START_UP_ORDER: [&str; 7] = [
    "bist",
    "lockstep",
    "erm",
    "tcm",
    "monitoring",
    "pads",
    "fccu",
];

/// A check that fails stops no step that follows it, so the enables, the EOUT pads and the FCCU are
/// configured before the safe state, and the result is false (SPH-CHIP-S32K3-052).
/// @relation(SPH-CHIP-S32K3-052, scope=function, role=Verifies)
#[test]
fn a_failed_check_still_configures_the_fccu() {
    let mut passing = StartUp::failing("");
    assert!(run_start_up_checks(&mut passing), "each check passes");
    assert_eq!(passing.order, START_UP_ORDER);
    for check in ["bist", "lockstep", "erm", "tcm", "monitoring", "fccu"] {
        let mut steps = StartUp::failing(check);
        assert!(!run_start_up_checks(&mut steps), "{check} fails");
        assert_eq!(steps.order, START_UP_ORDER, "{check} fails");
    }
}

/// The read-back of each control register of each ERM holds only with the value that the chip layer
/// wrote (SPH-CHIP-S32K3-033).
/// @relation(SPH-CHIP-S32K3-033, SPH-PORT-114, scope=function, role=Verifies)
#[test]
fn the_erm_read_back_refuses_each_changed_bit() {
    for channels in ERM_CHANNELS {
        for register in 0..ERM_CR.len() {
            let written = erm_control(channels, register);
            assert!(erm_control_holds(written, channels, register));
            for bit in 0..32 {
                let read = written ^ (1_u32 << bit);
                assert!(
                    !erm_control_holds(read, channels, register),
                    "CR{register} {bit}"
                );
            }
        }
    }
}
