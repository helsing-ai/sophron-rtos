// @relation(SPH-CHIP-H7-002, SPH-CHIP-H7-008, SPH-BLD-031, SPH-PORT-059, SPH-PORT-061, SPH-PORT-096, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The controlled pins of a board and the peripherals that the safe state stops, from the board
//! declaration (SPH-PORT-054). The build checks each entry with the constant functions here
//! (SPH-BLD-031); the reset handler and the safe state apply them (SPH-CHIP-H7-002, SPH-CHIP-H7-008).

use crate::pins::{Pin, port_of};
use crate::registers::{RCC, reg};
use hs_sophron_register::Register;
use hs_sophron_shim_core::same_name;

/// The two bits of GPIOx_PUPDR for no pull.
const NO_PULL: u32 = 0b00;
/// The two bits of GPIOx_PUPDR for the pull-up.
const PULL_UP: u32 = 0b01;
/// The two bits of GPIOx_PUPDR for the pull-down.
const PULL_DOWN: u32 = 0b10;

/// A controlled pin with its inactive state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ControlledPin {
    /// The pin.
    pub pin: Pin,
    /// True for the high level.
    pub high: bool,
    /// The two bits of GPIOx_PUPDR.
    pub pull: u32,
}

/// One register write of a stop: the bits of `clear` are cleared, then the bits of `set` are set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StopWrite {
    /// The register.
    pub register: Register<u32>,
    /// The bits to clear.
    pub clear: u32,
    /// The bits to set.
    pub set: u32,
}

/// A peripheral that the safe state stops: when its clock runs, each register write of `writes`
/// stops it, and the masked bits of a register set to a value change nothing else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stop {
    /// The clock enable register of the peripheral, and its bit. A peripheral with no clock
    /// generates no signal, and its registers are not written.
    pub clock: (Register<u32>, u32),
    /// The register writes that stop it.
    pub writes: &'static [StopWrite],
}

/// RCC_APB2ENR and its TIM1EN bit.
const TIM1_CLOCK: (Register<u32>, u32) = (reg::<RCC, 0xF0>(), 1);
/// RCC_APB1HENR and its FDCANEN bit, which clocks both controllers.
const FDCAN_CLOCK: (Register<u32>, u32) = (reg::<RCC, 0xEC>(), 1 << 8);
/// The bases of TIM1, FDCAN1 and FDCAN2 (RM0433 table 8).
const TIM1: usize = 0x4001_0000;
const FDCAN1: usize = 0x4000_A000;
const FDCAN2: usize = 0x4000_A400;
/// TIM1: BDTR cleared turns the outputs off (MOE), CR1 cleared stops the counter (RM0433 section
/// 39.4).
const TIM1_WRITES: [StopWrite; 2] = [
    StopWrite {
        register: reg::<TIM1, 0x44>(),
        clear: u32::MAX,
        set: 0,
    },
    StopWrite {
        register: reg::<TIM1, 0x00>(),
        clear: u32::MAX,
        set: 0,
    },
];
/// FDCANx_CCCR.INIT stops the transmissions (RM0433 section 56.5).
const FDCAN1_WRITES: [StopWrite; 1] = [StopWrite {
    register: reg::<FDCAN1, 0x18>(),
    clear: 0,
    set: 1,
}];
const FDCAN2_WRITES: [StopWrite; 1] = [StopWrite {
    register: reg::<FDCAN2, 0x18>(),
    clear: 0,
    set: 1,
}];

/// Each peripheral that the safe state can stop, by its name in the board declaration.
const STOPS: [(&str, Stop); 3] = [
    (
        "tim1",
        Stop {
            clock: TIM1_CLOCK,
            writes: &TIM1_WRITES,
        },
    ),
    (
        "fdcan1",
        Stop {
            clock: FDCAN_CLOCK,
            writes: &FDCAN1_WRITES,
        },
    ),
    (
        "fdcan2",
        Stop {
            clock: FDCAN_CLOCK,
            writes: &FDCAN2_WRITES,
        },
    ),
];

/// Gives the controlled pin of a board entry, or `None` when the chip layer has no such port, pin,
/// level or pull (SPH-BLD-031).
pub const fn controlled_pin(
    port: &str,
    number: u32,
    level: &str,
    pull: &str,
) -> Option<ControlledPin> {
    let Some(index) = port_of(port) else {
        return None;
    };
    if number > 15 {
        return None;
    }
    let high = if same_name(level, "high") {
        true
    } else if same_name(level, "low") {
        false
    } else {
        return None;
    };
    let Some(pull) = pull_bits(pull) else {
        return None;
    };
    Some(ControlledPin {
        pin: Pin {
            port: index,
            number,
        },
        high,
        pull,
    })
}

/// Gives the GPIOx_PUPDR bits of a pull name.
const fn pull_bits(pull: &str) -> Option<u32> {
    if same_name(pull, "none") {
        return Some(NO_PULL);
    }
    if same_name(pull, "up") {
        return Some(PULL_UP);
    }
    if same_name(pull, "down") {
        return Some(PULL_DOWN);
    }
    None
}

/// Gives the peripheral of a name that the safe state can stop, or `None` (SPH-BLD-031).
pub const fn safe_state_stop(name: &str) -> Option<Stop> {
    let mut rest = STOPS.as_slice();
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one entry of `STOPS`.
    while let Some(((candidate, stop), tail)) = rest.split_first() {
        if same_name(candidate, name) {
            return Some(*stop);
        }
        rest = tail;
    }
    None
}

#[cfg(test)]
mod tests;
