// @relation(SPH-CHIP-S32K3-008, SPH-CHIP-S32K3-009, SPH-PORT-059, SPH-BLD-031, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The pins of the SIUL2 of the S32K358 (S32K3 reference manual, chapter 10): the controlled pins of a
//! board and the peripherals that the safe state stops, from the board declaration (SPH-PORT-054).
//! The build checks each entry with the constant functions here (SPH-BLD-031).
//!
//! The index of a pin is the index of its MSCR register: 32 times the port, A to H, plus the pin.

use hs_sophron_shim_core::same_name;

/// MSCR.OBE: the output buffer is on.
pub const MSCR_OBE: u32 = 1 << 21;
/// MSCR.IBE: the input buffer is on.
pub const MSCR_IBE: u32 = 1 << 19;
/// MSCR.PUE: the pull is on.
pub const MSCR_PUE: u32 = 1 << 13;
/// MSCR.PUS: the pull is up; clear for down.
pub const MSCR_PUS: u32 = 1 << 11;
/// MSCR.SMC: the pad keeps its function in the FAULT state of the FCCU. With SMC clear, the chip puts
/// the pad at high impedance in that state (S32K3 reference manual, section 4.5.7).
pub const MSCR_SMC: u32 = 1 << 5;
/// The number of pins of a port.
const PORT_PINS: u32 = 32;
/// The ports of the S32K358, in the order of their index (section 10.1.2).
const PORTS: [&str; 8] = ["pta", "ptb", "ptc", "ptd", "pte", "ptf", "ptg", "pth"];
/// The highest pin index of the S32K358: PTH12 (section 10.1.1).
const LAST_PIN: u32 = 236;

/// Gives the index of a port, or `None` for a name that is not a port of the S32K358.
const fn port_index(port: &str) -> Option<u32> {
    let mut index = 0_u32;
    let mut rest = PORTS.as_slice();
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one entry of `PORTS`.
    while let Some((candidate, tail)) = rest.split_first() {
        if same_name(candidate, port) {
            return Some(index);
        }
        index = index.saturating_add(1);
        rest = tail;
    }
    None
}

/// Gives the MSCR index of pin `number` of `port`, or `None` when the S32K358 has no such pin.
pub const fn pin_index(port: &str, number: u32) -> Option<u32> {
    let Some(port) = port_index(port) else {
        return None;
    };
    if number >= PORT_PINS {
        return None;
    }
    let index = port.saturating_mul(PORT_PINS).saturating_add(number);
    if index > LAST_PIN {
        return None;
    }
    Some(index)
}

/// Gives the pull bits of MSCR for a pull name, or `None` for a name that is not `up`, `down` or
/// `none`.
pub const fn pull_bits(pull: &str) -> Option<u32> {
    if same_name(pull, "up") {
        return Some(MSCR_PUE | MSCR_PUS);
    }
    if same_name(pull, "down") {
        return Some(MSCR_PUE);
    }
    if same_name(pull, "none") {
        return Some(0);
    }
    None
}

/// A controlled pin with its inactive state (SPH-CHIP-S32K3-008).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ControlledPin {
    /// The MSCR index of the pin.
    pub pin: u32,
    /// True for the high level.
    pub high: bool,
    /// The MSCR value of the pin as an output: the output buffer, the pull, and GPIO as the source.
    pub mscr: u32,
}

/// Gives the controlled pin of a board entry, or `None` when the chip layer does not support it: a
/// pin that the S32K358 does not have, a level that is not `high` or `low`, or an unknown pull
/// (SPH-BLD-031).
pub const fn controlled_pin(
    port: &str,
    number: u32,
    level: &str,
    pull: &str,
) -> Option<ControlledPin> {
    let Some(pin) = pin_index(port, number) else {
        return None;
    };
    let high = same_name(level, "high");
    let low = same_name(level, "low");
    if !high && !low {
        return None;
    }
    let Some(pull) = pull_bits(pull) else {
        return None;
    };
    Some(ControlledPin {
        pin,
        high,
        mscr: MSCR_OBE | pull,
    })
}

/// A peripheral that the safe state stops. The chip layer stops no peripheral in the safe state, so a
/// board that names one does not build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stop;

/// Gives the peripheral of a name that the safe state stops, or `None` when the chip layer cannot
/// stop it (SPH-BLD-031).
pub const fn safe_state_stop(_name: &str) -> Option<Stop> {
    None
}

/// Gives the pin count of a port, for the check of a pin number of the manifest (SPH-BLD-033).
pub const fn pin_count(port: &str) -> u32 {
    if port_index(port).is_some() {
        return PORT_PINS;
    }
    0
}
