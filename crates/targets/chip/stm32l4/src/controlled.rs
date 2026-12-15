// @relation(SPH-CHIP-L4-005, SPH-CHIP-L4-030, SPH-PORT-054, SPH-BLD-031, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The controlled pins of a board and the peripherals that the safe state stops, from the board
//! declaration (SPH-PORT-054). The build checks each entry with the constant functions here
//! (SPH-BLD-031); the reset handler and the safe state apply them (SPH-CHIP-L4-005, SPH-CHIP-L4-030).

use crate::pins::{Pin, on_package, port_of};
use crate::registers::{RCC, reg};
use hs_sophron_register::Register;
use hs_sophron_shim_core::same_name;

/// The two bits of GPIOx_PUPDR for no pull (RM0394, section 8.5.4).
pub const NO_PULL: u32 = 0b00;
/// The two bits of GPIOx_PUPDR for the pull-up.
pub const PULL_UP: u32 = 0b01;
/// The two bits of GPIOx_PUPDR for the pull-down.
pub const PULL_DOWN: u32 = 0b10;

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

/// A peripheral that the safe state stops: when its clock runs, each register write of `writes` stops
/// it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stop {
    /// The clock enable register of the peripheral, and its bit. A peripheral with no clock generates
    /// no signal, and its registers are not written.
    pub clock: (Register<u32>, u32),
    /// The register writes that stop it.
    pub writes: &'static [StopWrite],
}

/// RCC_APB1ENR1 and its CAN1EN bit, 25 (RM0394, section 6.4.18).
const CAN1_CLOCK: (Register<u32>, u32) = (reg::<RCC, 0x58>(), 1 << 25);
/// RCC_APB1RSTR1 (RM0394, section 6.4.12).
const RCC_APB1RSTR1: Register<u32> = reg::<RCC, 0x38>();
/// RCC_APB1RSTR1.CAN1RST, bit 25 (RM0394, section 6.4.12).
pub const APB1RSTR1_CAN1RST: u32 = 1 << 25;
/// A pulse of CAN1RST. After a reset the bxCAN is in Sleep mode, and an internal pull-up holds CANTX
/// recessive (RM0394, section 45.4), so the pulse stops the output at once. A request of the
/// initialisation mode would wait for the end of the current frame, and for an idle bus
/// (RM0394, section 45.4.1) (SPH-CHIP-L4-030).
const CAN1_WRITES: [StopWrite; 2] = [
    StopWrite {
        register: RCC_APB1RSTR1,
        clear: 0,
        set: APB1RSTR1_CAN1RST,
    },
    StopWrite {
        register: RCC_APB1RSTR1,
        clear: APB1RSTR1_CAN1RST,
        set: 0,
    },
];

/// Each peripheral that the safe state can stop, by its name in the board declaration.
const STOPS: [(&str, Stop); 1] = [(
    "can1",
    Stop {
        clock: CAN1_CLOCK,
        writes: &CAN1_WRITES,
    },
)];

/// Gives the controlled pin of a board entry, or `None` when the package has no such pin, or the
/// chip layer has no such level or pull (SPH-BLD-031).
pub const fn controlled_pin(
    port: &str,
    number: u32,
    level: &str,
    pull: &str,
) -> Option<ControlledPin> {
    let Some(index) = port_of(port) else {
        return None;
    };
    if !on_package(index, number) {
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

/// The GPIOx_BSRR word that drives `controlled` to its inactive level: bit n sets pin n, bit n + 16
/// resets it, and no other pin changes (RM0394, section 8.5.7).
pub const fn inactive_word(controlled: ControlledPin) -> u32 {
    let shift = if controlled.high {
        controlled.pin.number
    } else {
        controlled.pin.number.saturating_add(16)
    };
    let Some(bit) = 1_u32.checked_shl(shift) else {
        return 0;
    };
    bit
}

#[cfg(test)]
mod tests;
