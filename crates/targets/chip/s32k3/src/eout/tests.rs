// @relation(SPH-CHIP-S32K3-050, SPH-CHIP-S32K3-051, SPH-BLD-063, SPH-PORT-114, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the EOUT pads and of the check of their levels.
#![allow(
    clippy::expect_used,
    clippy::arithmetic_side_effects,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use super::*;
use crate::pins::{MSCR_IBE, MSCR_OBE, MSCR_SMC};

/// The fault pins of the FRDM-A-S32K358: EOUT0 on PTE15 and EOUT1 on PTE16.
const FRDM: [(&str, &str, u8); 2] = [("eout0", "pte", 15), ("eout1", "pte", 16)];

/// The pads of FCCU_ERR0 and FCCU_ERR1 of the IO signal table of the S32K358, with the source of each,
/// the output and the input buffer on, and SMC set, so that the pad shows the FAULT state
/// (SPH-CHIP-S32K3-050).
/// @relation(SPH-CHIP-S32K3-050, scope=function, role=Verifies)
#[test]
fn each_pad_of_the_io_signal_table_selects_its_signal() {
    assert_eq!(MSCR_SMC, 1 << 5, "the IO signal table: SMC[5]");
    for (signal, port, number, pin, source) in [
        ("eout0", "pta", 2, 2, 0b0001),
        ("eout0", "pte", 15, 143, 0b0001),
        ("eout0", "ptf", 14, 174, 0b0100),
        ("eout1", "pta", 3, 3, 0b0001),
        ("eout1", "pte", 16, 144, 0b0001),
        ("eout1", "ptf", 15, 175, 0b0101),
    ] {
        assert_eq!(
            fault_pad(signal, port, number),
            Some(FaultPad {
                pin,
                mscr: MSCR_OBE | MSCR_IBE | MSCR_SMC | source,
            }),
            "{signal} on {port}{number}"
        );
    }
}

/// A pad that does not carry the signal, a signal that the chip layer does not know, and a pin that
/// the S32K358 does not have give no pad (SPH-CHIP-S32K3-050).
/// @relation(SPH-CHIP-S32K3-050, scope=function, role=Verifies)
#[test]
fn a_pad_that_does_not_carry_the_signal_gives_no_pad() {
    assert_eq!(fault_pad("eout0", "pte", 16), None, "the pad of EOUT1");
    assert_eq!(fault_pad("eout1", "pte", 15), None, "the pad of EOUT0");
    assert_eq!(fault_pad("eout2", "pte", 15), None, "no such signal");
    assert_eq!(fault_pad("eout0", "pti", 15), None, "no such port");
    assert_eq!(fault_pad("eout0", "pta", 99), None, "no such pin");
}

/// The fault pins of the FRDM-A-S32K358 give the pads of EOUT0 and EOUT1 in either order
/// (SPH-CHIP-S32K3-050, SPH-BLD-063).
/// @relation(SPH-CHIP-S32K3-050, SPH-BLD-063, scope=function, role=Verifies)
#[test]
fn the_fault_pins_of_the_board_give_both_pads() {
    let pads = eout_pads(&FRDM).expect("the FRDM-A-S32K358 names both pads");
    assert_eq!(pads.eout0.pin, 143);
    assert_eq!(pads.eout1.pin, 144);
    let [first, second] = FRDM;
    assert_eq!(eout_pads(&[second, first]), Some(pads));
}

/// A board that names no pad for one of the signals, that names a pad that does not carry its signal,
/// or that names a signal that the chip layer does not know does not build (SPH-CHIP-S32K3-050).
/// @relation(SPH-CHIP-S32K3-050, SPH-BLD-063, scope=function, role=Verifies)
#[test]
fn a_board_without_both_pads_does_not_build() {
    let [eout0, eout1] = FRDM;
    assert_eq!(eout_pads(&[]), None);
    assert_eq!(eout_pads(&[eout0]), None, "no pad of EOUT1");
    assert_eq!(eout_pads(&[eout1]), None, "no pad of EOUT0");
    assert_eq!(
        eout_pads(&[eout0, ("eout1", "pte", 17)]),
        None,
        "PTE17 does not carry FCCU_ERR1"
    );
    assert_eq!(
        eout_pads(&[eout0, eout1, ("nmi", "pta", 0)]),
        None,
        "a signal that the chip layer does not know"
    );
}

/// The levels of the pads pass only with EOUT0 high and EOUT1 low, the non-faulty state of the
/// Bi-Stable protocol with CFG.PS = 0 (Table 300, SPH-CHIP-S32K3-051). The input register of pin n is
/// at 0x1500 plus n XOR 3 (section 10.6.23).
/// @relation(SPH-CHIP-S32K3-051, scope=function, role=Verifies)
#[test]
fn only_the_non_faulty_levels_pass() {
    assert!(eout_levels_hold(1, 0));
    assert!(!eout_levels_hold(0, 1), "the faulty state");
    assert!(!eout_levels_hold(0, 0), "both low");
    assert!(!eout_levels_hold(1, 1), "both high");
    assert_eq!(GPDI, 0x1500);
}

/// The reading of the FRDM-A-S32K358 after the lock: MSCR 0x0028_0021 on both pads, STAT with
/// PhysicErrorPin 01b in the NORMAL state, EOUT0 high and EOUT1 low.
fn frdm_reading() -> EoutReading {
    EoutReading {
        mscr0: 0x0028_0021,
        mscr1: 0x0028_0021,
        stat: 0b01 << 4,
        level0: 1,
        level1: 0,
    }
}

/// Tells whether the pad check of the pads of the FRDM-A-S32K358 passes with `reading`.
fn frdm_pads_hold(reading: &EoutReading) -> bool {
    let pads = eout_pads(&FRDM).expect("the FRDM-A-S32K358 names both pads");
    eout_pads_hold(&pads, reading)
}

/// The pad check passes with the reading of the FRDM-A-S32K358, and refuses a reading with a
/// changed bit of the MSCR of either pad (SPH-CHIP-S32K3-051).
/// @relation(SPH-CHIP-S32K3-051, SPH-PORT-114, scope=function, role=Verifies)
#[test]
fn the_pad_check_refuses_each_changed_bit_of_an_mscr() {
    let good = frdm_reading();
    assert!(frdm_pads_hold(&good), "the reading of the FRDM-A-S32K358");
    for bit in 0..32 {
        let flip = 1_u32 << bit;
        let mscr0 = EoutReading {
            mscr0: good.mscr0 ^ flip,
            ..good
        };
        let mscr1 = EoutReading {
            mscr1: good.mscr1 ^ flip,
            ..good
        };
        assert!(!frdm_pads_hold(&mscr0), "MSCR of EOUT0, bit {bit}");
        assert!(!frdm_pads_hold(&mscr1), "MSCR of EOUT1, bit {bit}");
    }
}

/// The pad check refuses each value of PhysicErrorPin, bits 5:4 of STAT, other than 01b, the
/// non-faulty levels that the FCCU drives, and ignores each other bit of STAT (section 52.7.1.14,
/// SPH-CHIP-S32K3-051).
/// @relation(SPH-CHIP-S32K3-051, scope=function, role=Verifies)
#[test]
fn the_pad_check_needs_the_fccu_to_drive_the_non_faulty_levels() {
    let good = frdm_reading();
    assert_eq!(STAT_PHYSIC_ERROR_PIN, 0b11_0000);
    for driven in [0b00, 0b10, 0b11] {
        let reading = EoutReading {
            stat: driven << 4,
            ..good
        };
        assert!(!frdm_pads_hold(&reading), "PhysicErrorPin {driven:02b}");
    }
    let other_bits = EoutReading {
        stat: good.stat | 0b1100_0111,
        ..good
    };
    assert!(frdm_pads_hold(&other_bits), "only PhysicErrorPin counts");
}

/// The pad check refuses each pair of pad levels other than EOUT0 high and EOUT1 low
/// (SPH-CHIP-S32K3-051).
/// @relation(SPH-CHIP-S32K3-051, scope=function, role=Verifies)
#[test]
fn the_pad_check_needs_the_non_faulty_pad_levels() {
    let good = frdm_reading();
    for (level0, level1) in [(0, 1), (0, 0), (1, 1)] {
        let reading = EoutReading {
            level0,
            level1,
            ..good
        };
        assert!(!frdm_pads_hold(&reading), "levels {level0} {level1}");
    }
}

/// The input byte of pin n is at GPDI plus n XOR 3, so the little-endian word of pins 4k to 4k + 3
/// holds pin 4k + m in its byte 3 - m: PTE15, pin 143, in byte 0 of word 35, and PTE16, pin 144, in
/// byte 3 of word 36. Only bit 0 of the byte, PDI, counts (section 10.6.23, SPH-CHIP-S32K3-051).
/// @relation(SPH-CHIP-S32K3-051, scope=function, role=Verifies)
#[test]
fn the_level_of_a_pad_is_bit_0_of_its_byte_of_the_gpdi_word() {
    assert_eq!((gpdi_word(143), gpdi_word(144)), (35, 36));
    assert_eq!(pad_level(0x0000_0001, 143), 1);
    assert_eq!(pad_level(0x0100_0000, 143), 0, "the byte of pin 140");
    assert_eq!(pad_level(0x0100_0000, 144), 1);
    assert_eq!(pad_level(0x0000_0001, 144), 0, "the byte of pin 147");
    for m in 0..4 {
        let pin = 140 + m;
        let byte_address = (pin ^ 3) & 3;
        let word = 1_u32 << (8 * byte_address);
        assert_eq!(pad_level(word, pin), 1, "pin {pin}");
        assert_eq!(pad_level(!word, pin), 0, "pin {pin}");
        assert_eq!(
            pad_level(0xFE_u32 << (8 * byte_address), pin),
            0,
            "pin {pin}: PDI only"
        );
    }
}
