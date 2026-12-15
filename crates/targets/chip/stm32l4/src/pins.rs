// @relation(SPH-CHIP-L4-023, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The pins of the STM32L431CC in the UFQFPN48 package, and the check of a pin that a board
//! declaration states for a peripheral (SPH-CHIP-L4-023, SPH-PORT-070). The package has PA0 to PA15, PB0
//! to PB15, PC13 to PC15, PH0, PH1 and PH3 (DS11453, table 15).

use hs_sophron_shim_core::same_name;

/// The number of GPIO ports that the chip layer names: A to H. Ports D to G have no pin on the
/// package.
pub const PORT_COUNT: usize = 8;
/// The index of GPIOA.
pub const GPIOA: u8 = 0;
/// The index of GPIOB.
pub const GPIOB: u8 = 1;
/// The index of GPIOC.
pub const GPIOC: u8 = 2;
/// The index of GPIOH.
pub const GPIOH: u8 = 7;

/// The pins of each port that the package has, as a bit for each pin, in the order A to H
/// (DS11453, table 15).
pub const PACKAGE_PINS: [u16; PORT_COUNT] = [
    0xFFFF, 0xFFFF, 0xE000, 0x0000, 0x0000, 0x0000, 0x0000, 0x000B,
];

/// A pin: the index of its GPIO port and its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pin {
    /// The index of the GPIO port: 0 for GPIOA to 7 for GPIOH.
    pub port: u8,
    /// The pin number, 0 to 15.
    pub number: u32,
}

/// Gives the index of a GPIO port by its name in the board declaration, `gpioa`, `gpiob`, `gpioc`
/// or `gpioh`, or `None` for a port with no pin on the package or another name.
pub const fn port_of(name: &str) -> Option<u8> {
    let [b'g', b'p', b'i', b'o', letter] = name.as_bytes() else {
        return None;
    };
    let Some(index) = letter.checked_sub(b'a') else {
        return None;
    };
    let Some(pins) = pins_of(index) else {
        return None;
    };
    if pins == 0 {
        return None;
    }
    Some(index)
}

/// Gives the pins of the package on the port of index `port`, or `None` for an index past GPIOH.
const fn pins_of(port: u8) -> Option<u16> {
    let mut rest = PACKAGE_PINS.as_slice();
    let mut position: u8 = 0;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one entry of `PACKAGE_PINS`.
    while let Some((pins, tail)) = rest.split_first() {
        if position == port {
            return Some(*pins);
        }
        position = position.saturating_add(1);
        rest = tail;
    }
    None
}

/// Tells whether the package has pin `number` of the port of index `port`.
pub const fn on_package(port: u8, number: u32) -> bool {
    let Some(pins) = pins_of(port) else {
        return false;
    };
    let Some(bit) = 1_u16.checked_shl(number) else {
        return false;
    };
    pins & bit != 0
}

/// Widens a byte to a word: `u32::from` is not a constant function.
pub(crate) const fn wide(byte: u8) -> u32 {
    u32::from_le_bytes([byte, 0, 0, 0])
}

/// An alternate function: the input of the pin multiplexer that connects the pin to a peripheral, the
/// column of DS11453, tables 16 and 17, with the same number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AlternateFunction(u32);

impl AlternateFunction {
    /// The function 0 of an analog input of the ADC, which takes analog mode and no alternate
    /// function (SPH-CHIP-L4-026).
    pub const ANALOG: AlternateFunction = AlternateFunction(0);
    /// Column AF3: USART2 RX on PA15.
    pub const AF3: AlternateFunction = AlternateFunction(3);
    /// Column AF4: I2C1.
    pub const AF4: AlternateFunction = AlternateFunction(4);
    /// Column AF7: USART1 and USART2.
    pub const AF7: AlternateFunction = AlternateFunction(7);
    /// Column AF9: CAN1.
    pub const AF9: AlternateFunction = AlternateFunction(9);

    /// Gives the value of the four-bit field of GPIOx_AFRL or GPIOx_AFRH.
    pub const fn field(self) -> u32 {
        self.0
    }
}

/// The output stage of a pin: GPIOx_OTYPER.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputType {
    /// The pin drives the line high and low.
    PushPull,
    /// The pin only drives the line low.
    OpenDrain,
}

/// A pin of a peripheral, as a board declaration states it (SPH-PORT-070).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoardPin {
    /// The pin.
    pub pin: Pin,
    /// The alternate function.
    pub function: AlternateFunction,
    /// The output stage.
    pub output: OutputType,
}

/// Gives the pin of a board entry, or `None` when the package has no such pin, or the chip layer has
/// no such alternate function or output type (SPH-CHIP-L4-023, SPH-BLD-037). The build evaluates it in a
/// constant for each pin of the board declaration.
pub const fn board_pin(port: &str, number: u32, function: u32, output: &str) -> Option<BoardPin> {
    let Some(index) = port_of(port) else {
        return None;
    };
    if !on_package(index, number) || function > 15 {
        return None;
    }
    let output = if same_name(output, "push-pull") {
        OutputType::PushPull
    } else if same_name(output, "open-drain") {
        OutputType::OpenDrain
    } else {
        return None;
    };
    Some(BoardPin {
        pin: Pin {
            port: index,
            number,
        },
        function: AlternateFunction(function),
        output,
    })
}

/// One pin that can carry a signal of a peripheral, with its alternate function and the output stage
/// that the signal needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Candidate {
    /// The pin.
    pub pin: Pin,
    /// The alternate function that connects the pin to the signal.
    pub function: AlternateFunction,
    /// The output stage that the signal needs, or `None` when the signal accepts either.
    pub output: Option<OutputType>,
}

/// The pins that can carry one signal of a peripheral.
pub type Signal = &'static [Candidate];

/// Tells whether `pin` is one of the candidates of `signal`, with the same alternate function and an
/// output stage that the signal accepts.
pub const fn carries(signal: Signal, pin: &BoardPin) -> bool {
    let mut rest = signal;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one candidate of `signal`.
    while let Some((candidate, tail)) = rest.split_first() {
        let same_pin = candidate.pin.port == pin.pin.port && candidate.pin.number == pin.pin.number;
        let output = accepts(candidate.output, pin.output);
        if same_pin && candidate.function.0 == pin.function.0 && output {
            return true;
        }
        rest = tail;
    }
    false
}

/// Tells whether the output stage `needed` of a signal accepts the output stage `given` of a pin.
const fn accepts(needed: Option<OutputType>, given: OutputType) -> bool {
    let Some(needed) = needed else {
        return true;
    };
    is_open_drain(needed) == is_open_drain(given)
}

/// Tells whether an output stage is open-drain.
const fn is_open_drain(output: OutputType) -> bool {
    if let OutputType::OpenDrain = output {
        return true;
    }
    false
}

/// Tells whether `pins` give each signal of `signals` exactly one pin, and no other pin
/// (SPH-CHIP-L4-023).
pub const fn covers_each_signal(signals: &[Signal], pins: &[BoardPin]) -> bool {
    if signals.len() != pins.len() {
        return false;
    }
    let mut rest = signals;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one signal of `signals`.
    while let Some((signal, tail)) = rest.split_first() {
        if carriers(signal, pins) != 1 {
            return false;
        }
        rest = tail;
    }
    true
}

/// Gives the number of pins of `pins` that carry `signal`.
const fn carriers(signal: Signal, pins: &[BoardPin]) -> usize {
    let mut count: usize = 0;
    let mut rest = pins;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one pin of `pins`.
    while let Some((pin, tail)) = rest.split_first() {
        if carries(signal, pin) {
            count = count.saturating_add(1);
        }
        rest = tail;
    }
    count
}

#[cfg(test)]
mod tests;
