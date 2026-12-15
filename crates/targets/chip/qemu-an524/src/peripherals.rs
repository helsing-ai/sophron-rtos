// @relation(SPH-PORT-026, SPH-PORT-027, SPH-BLD-016, SPH-BLD-021, SPH-BLD-022, SPH-BLD-025, SPH-BLD-026, SPH-BLD-027, SPH-BLD-031, SPH-PORT-075, SPH-PORT-084, SPH-SHIM-072, SPH-PORT-105, SPH-PORT-107, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The peripherals that a task of the emulated machine can own (SPH-PORT-026). The emulator gives
//! each peripheral a clock and no pins, so the chip layer has nothing to enable for them
//! (SPH-PORT-027).

use hs_sophron_shim_core::{Area, same_name};

/// The register block of UART0 of mps3-an524, which a task may own (SPH-SHIM-072): the 4 KiB port 3 of
/// the expansion APB controller 2, at its Non-secure address and at its Secure alias (Arm application
/// note AN524, memory map; see also `ppc`).
pub const TASK_PERIPHERAL_AREAS: [Area; 2] = [
    Area {
        base: 0x4130_3000,
        size: 0x1000,
    },
    Area {
        base: 0x5130_3000,
        size: 0x1000,
    },
];

/// The register blocks that the chip layer permits a safety task only to own (SPH-PORT-105): none.
pub const SAFETY_TASK_AREAS: [Area; 0] = [];

/// The areas of factory data that the chip layer permits a task to read (SPH-PORT-107): none.
pub const READ_ONLY_AREAS: [Area; 0] = [];

/// A peripheral that a task can own. It needs no clock and no pins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskPeripheral;

/// Each peripheral that the chip layer supports for a task, by the name of the board declaration.
pub const TASK_PERIPHERALS: [&str; 1] = ["uart0"];

/// Gives the peripheral of a name, or `None` when the chip layer does not support it for a task
/// (SPH-PORT-026). The build evaluates it in a constant for each peripheral of the manifest.
pub const fn task_peripheral(name: &str) -> Option<TaskPeripheral> {
    let mut rest = TASK_PERIPHERALS.as_slice();
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one entry of `TASK_PERIPHERALS`.
    while let Some((candidate, tail)) = rest.split_first() {
        if same_name(candidate, name) {
            return Some(TaskPeripheral);
        }
        rest = tail;
    }
    None
}

/// Tells whether a pin of a GPIO port is a pin of one of `peripherals`. The emulated machine gives
/// its peripherals no pins, so no pin is one (SPH-BLD-016).
pub const fn is_peripheral_pin(_peripherals: &[TaskPeripheral], _port: &str, _pin: u32) -> bool {
    false
}

/// Gives the number of pins of GPIO port `port`. The emulated machine has no GPIO port that a task
/// can own, so it gives 0, and a manifest that names a pin does not build (SPH-BLD-033).
pub const fn pin_count(_port: &str) -> u32 {
    0
}

/// A controlled pin of a board. The emulated machine has no pin that drives an effect outside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ControlledPin;

/// A peripheral that the safe state stops. The emulated machine has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stop;

/// Gives the controlled pin of a board entry. The emulated machine has no such pin, so it gives
/// `None` (SPH-BLD-031).
pub const fn controlled_pin(
    _port: &str,
    _pin: u32,
    _level: &str,
    _pull: &str,
) -> Option<ControlledPin> {
    None
}

/// Gives the peripheral of a name that the safe state stops. The emulated machine has none, so it
/// gives `None` (SPH-BLD-031).
pub const fn safe_state_stop(_name: &str) -> Option<Stop> {
    None
}

/// The external oscillator of a board. The emulated machine has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Oscillator;

/// Gives the oscillator of a board declaration. The emulated machine takes no oscillator, so it
/// gives `None` (SPH-PORT-075).
pub const fn oscillator(_frequency_hz: u32, _mode: &str) -> Option<Oscillator> {
    None
}

/// True: the emulated machine has no GPIO port that a task can own, so no task can change the pin of
/// another task (SPH-BLD-027).
pub const ISOLATES_EACH_PIN: bool = true;

/// Gives the pins of a GPIO port that the peripherals use. The emulated machine gives its
/// peripherals no pins, so it gives none (SPH-BLD-026).
pub const fn port_pins(_peripherals: &[TaskPeripheral], _counted: &[bool], _port: &str) -> u64 {
    0
}

/// Gives `peripheral` with the VBUS sensing of the board declaration. The emulated machine has no
/// USB peripheral, so a peripheral that states the sensing does not build (SPH-BLD-022).
pub const fn with_vbus_detect(
    peripheral: TaskPeripheral,
    vbus_detect: Option<bool>,
) -> Option<TaskPeripheral> {
    if vbus_detect.is_some() {
        return None;
    }
    Some(peripheral)
}

/// A pin of a peripheral that a board declaration states (SPH-PORT-070). The emulated machine gives its peripherals no pins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoardPin;

/// Gives the pin of a board entry. The emulated machine gives its peripherals no pins, so it gives `None`, and a board that states a pin does
/// not build (SPH-BLD-037).
pub const fn board_pin(_port: &str, _pin: u32, _function: u32, _output: &str) -> Option<BoardPin> {
    None
}

/// Gives `peripheral` with the pins that the board declaration states for it. The emulated machine gives its peripherals no pins, so it accepts
/// an empty list only (SPH-BLD-037).
pub const fn with_pins(
    peripheral: TaskPeripheral,
    pins: &'static [BoardPin],
) -> Option<TaskPeripheral> {
    if !pins.is_empty() {
        return None;
    }
    Some(peripheral)
}

/// Gives `peripheral` with the card detect switch of the board declaration. The emulated machine
/// has no card controller, so a peripheral that states a switch does not build (SPH-BLD-025).
pub const fn with_card_detect(
    peripheral: TaskPeripheral,
    detect: Option<(&str, u32)>,
) -> Option<TaskPeripheral> {
    if detect.is_some() {
        return None;
    }
    Some(peripheral)
}

/// Gives `peripheral` with the link of the board declaration. The emulated machine has no network peripheral, so a peripheral that states a
/// link does not build (SPH-PORT-084).
pub const fn with_link(
    peripheral: TaskPeripheral,
    link: Option<(u32, bool)>,
) -> Option<TaskPeripheral> {
    if link.is_some() {
        return None;
    }
    Some(peripheral)
}

/// A line of a shared interrupt controller. The emulated machine has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InterruptLine;

/// Gives the setting of a line of a shared interrupt controller. The emulated machine has no such
/// controller, so it supports no line, and a manifest that names one does not build (SPH-BLD-021).
pub const fn interrupt_line(
    _controller: &str,
    _port: &str,
    _pin: u8,
    _edge: &str,
    _irq: u8,
) -> Option<InterruptLine> {
    None
}

#[cfg(test)]
mod tests;
