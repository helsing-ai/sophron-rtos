// @relation(SPH-CHIP-H7-010, SPH-CHIP-H7-022, SPH-PORT-070, SPH-CHIP-H7-028, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The pin type of the peripherals (SPH-CHIP-H7-010), and the check of a pin that a board declaration
//! states (SPH-CHIP-H7-022, SPH-PORT-070).

use hs_sophron_shim_core::same_name;

/// The number of GPIO ports, A to K.
pub const PORT_COUNT: usize = 11;

/// A pin: the index of its GPIO port and its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pin {
    /// The index of the GPIO port: 0 for GPIOA to 10 for GPIOK.
    pub port: u8,
    /// The pin number, 0 to 15.
    pub number: u32,
}

/// Gives the index of a GPIO port by its name in the board declaration, `gpioa` to `gpiok`, or
/// `None` for another name.
pub(crate) const fn port_of(name: &str) -> Option<u8> {
    let [b'g', b'p', b'i', b'o', letter] = name.as_bytes() else {
        return None;
    };
    let Some(index) = letter.checked_sub(b'a') else {
        return None;
    };
    if index > 10 {
        return None;
    }
    Some(index)
}

/// Widens a byte: `u32::from` is not a constant function.
pub(crate) const fn wide(byte: u8) -> u32 {
    u32::from_le_bytes([byte, 0, 0, 0])
}

/// The output speed of a pin, a field of GPIOx_OSPEEDR.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speed {
    /// Medium speed: up to about 50 MHz at 3.3 V, enough for a bus of 8 MHz.
    Medium,
    /// High speed, at which DS12117 states the RMII timing of the Ethernet MAC (SPH-CHIP-H7-028).
    High,
    /// Very high speed, for a bus of 25 MHz or more (SPH-CHIP-H7-017).
    VeryHigh,
}

impl Speed {
    /// Gives the two bits of the field.
    pub const fn field(self) -> u32 {
        if let Speed::VeryHigh = self {
            return 0b11;
        }
        if let Speed::High = self {
            return 0b10;
        }
        0b01
    }
}

/// An alternate function of a pin: the input of the pin multiplexer that connects the pin to a
/// peripheral. Each constant is the column of the alternate function table of the datasheet with
/// the same name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AlternateFunction(u32);

impl AlternateFunction {
    /// Column AF0.
    pub const AF0: AlternateFunction = AlternateFunction(0);
    /// Column AF1.
    pub const AF1: AlternateFunction = AlternateFunction(1);
    /// Column AF2.
    pub const AF2: AlternateFunction = AlternateFunction(2);
    /// Column AF3.
    pub const AF3: AlternateFunction = AlternateFunction(3);
    /// Column AF4.
    pub const AF4: AlternateFunction = AlternateFunction(4);
    /// Column AF5.
    pub const AF5: AlternateFunction = AlternateFunction(5);
    /// Column AF6.
    pub const AF6: AlternateFunction = AlternateFunction(6);
    /// Column AF7.
    pub const AF7: AlternateFunction = AlternateFunction(7);
    /// Column AF8.
    pub const AF8: AlternateFunction = AlternateFunction(8);
    /// Column AF9.
    pub const AF9: AlternateFunction = AlternateFunction(9);
    /// Column AF10.
    pub const AF10: AlternateFunction = AlternateFunction(10);
    /// Column AF11.
    pub const AF11: AlternateFunction = AlternateFunction(11);
    /// Column AF12.
    pub const AF12: AlternateFunction = AlternateFunction(12);
    /// Column AF13.
    pub const AF13: AlternateFunction = AlternateFunction(13);
    /// Column AF14.
    pub const AF14: AlternateFunction = AlternateFunction(14);
    /// Column AF15.
    pub const AF15: AlternateFunction = AlternateFunction(15);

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
    /// The pin only drives the line low, so that another device can also hold it low.
    OpenDrain,
}

/// A pin of a peripheral, as a board declaration states it: the pin, its alternate function and its
/// output stage (SPH-PORT-070).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoardPin {
    /// The pin.
    pub pin: Pin,
    /// The alternate function.
    pub function: AlternateFunction,
    /// The output stage.
    pub output: OutputType,
}

/// Gives the pin of a board entry, or `None` when the chip layer has no such port or pin, no such
/// alternate function, or no such output type (SPH-CHIP-H7-022, SPH-BLD-037). The build evaluates
/// it in a constant for each pin of the board declaration.
pub const fn board_pin(port: &str, number: u32, function: u32, output: &str) -> Option<BoardPin> {
    let Some(index) = port_of(port) else {
        return None;
    };
    if number > 15 || function > 15 {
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

/// One pin that can carry a signal of a peripheral, with its alternate function (DS12117, table 9).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Candidate {
    /// The pin.
    pub pin: Pin,
    /// The alternate function that connects the pin to the signal.
    pub function: AlternateFunction,
}

/// The pins that can carry one signal of a peripheral.
pub type Signal = &'static [Candidate];

/// Tells whether `pin` is one of the candidates of `signal`, with the same alternate function.
pub const fn carries(signal: Signal, pin: &BoardPin) -> bool {
    let mut rest = signal;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one candidate of `signal`.
    while let Some((candidate, tail)) = rest.split_first() {
        let same_pin = candidate.pin.port == pin.pin.port && candidate.pin.number == pin.pin.number;
        if same_pin && candidate.function.0 == pin.function.0 {
            return true;
        }
        rest = tail;
    }
    false
}

/// Tells whether `pins` give each signal of `signals` exactly one pin, and no other pin
/// (SPH-CHIP-H7-022).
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
