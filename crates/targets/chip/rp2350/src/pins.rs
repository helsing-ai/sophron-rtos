// @relation(SPH-CHIP-RP2350-008, SPH-CHIP-RP2350-009, SPH-PORT-059, SPH-PORT-061, SPH-BLD-031, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The controlled pins of a board and the peripherals that the safe state stops, from the board
//! declaration (SPH-PORT-054). The build checks each entry with the constant functions here
//! (SPH-BLD-031); the reset handler and the safe state apply them (SPH-CHIP-RP2350-008,
//! SPH-CHIP-RP2350-009).

use hs_sophron_shim_core::same_name;

/// PADS_BANK0 GPIOn bit ISO: the pad is isolated.
pub const PAD_ISO: u32 = 1 << 8;
/// PADS_BANK0 GPIOn bit IE: input enable.
pub const PAD_IE: u32 = 1 << 6;
/// PADS_BANK0 GPIOn bit PUE: pull-up enable.
pub const PAD_PUE: u32 = 1 << 3;
/// PADS_BANK0 GPIOn bit PDE: pull-down enable.
pub const PAD_PDE: u32 = 1 << 2;
/// PADS_BANK0 GPIOn: drive 4 mA (DRIVE = 1) and the Schmitt trigger.
const PAD_4MA_SCHMITT: u32 = (1 << 4) | (1 << 1);
/// The number of pins of the bank.
const BANK_PINS: u32 = 48;

/// A controlled pin with its inactive state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ControlledPin {
    /// The pin of the bank, 0 to 47.
    pub pin: u32,
    /// True for the high level.
    pub high: bool,
    /// The word of its pad register, with the pull and the isolation removed.
    pub pad: u32,
}

/// Gives the word of a pad register for a pin with input enable, the drive and the Schmitt trigger,
/// the pull of `pull`, and the isolation removed. `None` for a pull name that is not `up`, `down` or
/// `none`.
pub const fn pad_word(pull: &str) -> Option<u32> {
    let base = PAD_IE | PAD_4MA_SCHMITT;
    if same_name(pull, "up") {
        return Some(base | PAD_PUE);
    }
    if same_name(pull, "down") {
        return Some(base | PAD_PDE);
    }
    if same_name(pull, "none") {
        return Some(base);
    }
    None
}

/// Gives the controlled pin of a board entry, or `None` when the chip layer does not support it: a
/// port that is not the bank `gpio`, a pin at or above 48, a level that is not `high` or `low`, or an
/// unknown pull (SPH-BLD-031).
pub const fn controlled_pin(
    port: &str,
    number: u32,
    level: &str,
    pull: &str,
) -> Option<ControlledPin> {
    if !same_name(port, "gpio") || number >= BANK_PINS {
        return None;
    }
    let high = if same_name(level, "high") {
        true
    } else if same_name(level, "low") {
        false
    } else {
        return None;
    };
    let Some(pad) = pad_word(pull) else {
        return None;
    };
    Some(ControlledPin {
        pin: number,
        high,
        pad,
    })
}

/// A peripheral that the safe state stops: the safe state holds it in reset by its RESETS bit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stop {
    /// The RESETS bits.
    pub reset: u32,
}

/// The peripherals that the safe state can stop, with their RESETS bits.
const STOPS: [(&str, u32); 4] = [
    ("pwm", 1 << 16),
    ("uart0", 1 << 26),
    ("uart1", 1 << 27),
    ("pio0", 1 << 11),
];

/// Gives the peripheral of a name that the safe state stops, or `None` when the chip layer cannot
/// stop it (SPH-BLD-031).
pub const fn safe_state_stop(name: &str) -> Option<Stop> {
    let mut rest = STOPS.as_slice();
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one entry of `STOPS`.
    while let Some(((candidate, reset), tail)) = rest.split_first() {
        if same_name(candidate, name) {
            return Some(Stop { reset: *reset });
        }
        rest = tail;
    }
    None
}
