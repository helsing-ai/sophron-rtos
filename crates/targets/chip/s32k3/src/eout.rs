// @relation(SPH-CHIP-S32K3-050, SPH-CHIP-S32K3-051, SPH-BLD-063, SPH-PORT-114, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The pads of EOUT0 and EOUT1 of the FCCU on the S32K358 (SPH-CHIP-S32K3-050), and the check of
//! their MSCR values, of the levels that the FCCU drives and of their levels (SPH-CHIP-S32K3-051).
//! EOUT leaves the chip only on a pad that selects FCCU_ERR0 or
//! FCCU_ERR1, so the board declaration names the pads as its fault pins (SPH-BLD-063), and the
//! kernel build checks them with [`eout_pads`]. The values and the decisions are here for the host
//! tests; the register access is in the target build.

use crate::pins::{MSCR_IBE, MSCR_OBE, MSCR_SMC, pin_index};
use hs_sophron_shim_core::same_name;

/// The offset of GPDI0 in SIUL2. The input byte of pin n is at GPDI plus n XOR 3 (section 10.6.23).
pub const GPDI: usize = 0x1500;

/// Gives the index of the GPDI word that holds the input byte of pin `pin`: one word for each four
/// pins.
pub const fn gpdi_word(pin: u32) -> u32 {
    pin >> 2
}

/// Gives the input level of pin `pin` from the GPDI word that holds it. The byte of pin n is at
/// GPDI plus n XOR 3, so the word of pins 4k to 4k + 3 holds pin 4k + m in its byte 3 - m, bits 8 ×
/// (3 - m) and up (section 10.6.23).
pub const fn pad_level(word: u32, pin: u32) -> u8 {
    let shift = 24_u32.saturating_sub((pin & 3).saturating_mul(8));
    let Some(shifted) = word.checked_shr(shift) else {
        return 0;
    };
    let [byte, _, _, _] = shifted.to_le_bytes();
    byte & 1
}

/// The pads that carry FCCU_ERR0 (EOUT0) and FCCU_ERR1 (EOUT1) on the S32K358, as the signal, the
/// MSCR index of the pad and the source (MSCR.SSS) of the signal on it (IO signal table attached to
/// the reference manual).
const EOUT_FUNCTIONS: [(&str, u32, u32); 6] = [
    ("eout0", 2, 0b0001),
    ("eout0", 143, 0b0001),
    ("eout0", 174, 0b0100),
    ("eout1", 3, 0b0001),
    ("eout1", 144, 0b0001),
    ("eout1", 175, 0b0101),
];

/// A pad of a fault signal: its MSCR index, and the MSCR value that selects the signal with the output
/// and the input buffer on and SMC set. A pad that is not dedicated to EOUT goes to high impedance
/// in the FAULT state of the FCCU unless SMC is set, and then shows no fault (S32K3 reference manual,
/// section 4.5.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FaultPad {
    /// The MSCR index of the pad.
    pub pin: u32,
    /// The MSCR value of the pad.
    pub mscr: u32,
}

/// The pads of EOUT0 and EOUT1 (SPH-CHIP-S32K3-050).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EoutPads {
    /// The pad of EOUT0, FCCU_ERR0.
    pub eout0: FaultPad,
    /// The pad of EOUT1, FCCU_ERR1.
    pub eout1: FaultPad,
}

/// Gives the pad of fault signal `signal` on pin `number` of `port`, or `None` when the S32K358 has
/// no such pin or the pin does not carry the signal. The input buffer lets the chip layer read the
/// level of the pad (SPH-CHIP-S32K3-051).
pub const fn fault_pad(signal: &str, port: &str, number: u32) -> Option<FaultPad> {
    let Some(pin) = pin_index(port, number) else {
        return None;
    };
    let mut rest = EOUT_FUNCTIONS.as_slice();
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one entry of `EOUT_FUNCTIONS`.
    while let Some(((name, pad, source), tail)) = rest.split_first() {
        if same_name(name, signal) && *pad == pin {
            return Some(FaultPad {
                pin,
                mscr: MSCR_OBE | MSCR_IBE | MSCR_SMC | *source,
            });
        }
        rest = tail;
    }
    None
}

/// Gives the pads of EOUT0 and EOUT1 from the fault pins of a board declaration, as signal, port and
/// pin, or `None` when the board names no pad for one of them, names a pad that does not carry its
/// signal, or names a signal that the chip layer does not know (SPH-CHIP-S32K3-050). The kernel build
/// stops on `None`.
pub const fn eout_pads(pins: &[(&str, &str, u8)]) -> Option<EoutPads> {
    let mut eout0 = None;
    let mut eout1 = None;
    let mut rest = pins;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one fault pin of the board.
    while let Some(((signal, port, number), tail)) = rest.split_first() {
        let [byte] = number.to_le_bytes();
        let Some(pad) = fault_pad(signal, port, u32::from_le_bytes([byte, 0, 0, 0])) else {
            return None;
        };
        if same_name(signal, "eout0") {
            eout0 = Some(pad);
        } else {
            eout1 = Some(pad);
        }
        rest = tail;
    }
    let (Some(eout0), Some(eout1)) = (eout0, eout1) else {
        return None;
    };
    Some(EoutPads { eout0, eout1 })
}

/// Tells whether the input levels of the pads show the non-faulty state of the Bi-Stable protocol
/// with CFG.PS = 0: EOUT0 high and EOUT1 low (S32K3 reference manual, Table 300;
/// SPH-CHIP-S32K3-051).
pub const fn eout_levels_hold(eout0: u8, eout1: u8) -> bool {
    eout0 == 1 && eout1 == 0
}

/// STAT.PhysicErrorPin (bits 5:4) of the FCCU: the levels that the FCCU drives on EOUT1 and EOUT0
/// while the EOUT signals are active (section 52.7.1.14).
pub const STAT_PHYSIC_ERROR_PIN: u32 = 0b11 << 4;
/// PhysicErrorPin = 01b: EOUT1 low and EOUT0 high, the non-faulty state.
pub const PHYSIC_ERROR_PIN_NON_FAULTY: u32 = 0b01 << 4;

/// The values that the EOUT pad check reads (SPH-CHIP-S32K3-051).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EoutReading {
    /// The MSCR of the pad of EOUT0.
    pub mscr0: u32,
    /// The MSCR of the pad of EOUT1.
    pub mscr1: u32,
    /// STAT of the FCCU.
    pub stat: u32,
    /// The input level of the pad of EOUT0.
    pub level0: u8,
    /// The input level of the pad of EOUT1.
    pub level1: u8,
}

/// Tells whether a reading shows the pads of `pads` with their MSCR values, the FCCU driving the
/// non-faulty levels, and the pads at those levels (SPH-CHIP-S32K3-051).
pub const fn eout_pads_hold(pads: &EoutPads, reading: &EoutReading) -> bool {
    let selected = reading.mscr0 == pads.eout0.mscr && reading.mscr1 == pads.eout1.mscr;
    let driven = reading.stat & STAT_PHYSIC_ERROR_PIN == PHYSIC_ERROR_PIN_NON_FAULTY;
    selected && driven && eout_levels_hold(reading.level0, reading.level1)
}

#[cfg(test)]
mod tests;
