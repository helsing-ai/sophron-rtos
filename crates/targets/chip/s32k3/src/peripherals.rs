// @relation(SPH-CHIP-S32K3-007, SPH-PORT-026, SPH-PORT-027, SPH-BLD-016, SPH-BLD-021, SPH-BLD-022, SPH-BLD-025, SPH-BLD-026, SPH-BLD-027, SPH-PORT-070, SPH-BLD-037, SPH-PORT-084, SPH-CHIP-S32K3-016, SPH-CHIP-S32K3-022, SPH-SHIM-072, SPH-PORT-105, SPH-PORT-107, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The peripherals that a task can own on the S32K358, with the clock and the pins of each
//! (SPH-PORT-026). When the shim core boots, the chip layer enables the clock of each peripheral of a
//! task through MC_ME and gives each of its pins its function (SPH-CHIP-S32K3-007).

use crate::gmac::{GMAC_PINS, rmii_divider};
use crate::pins::{MSCR_IBE, MSCR_OBE};
use hs_sophron_shim_core::{Area, same_name};

/// The register blocks of the peripherals that a task may own on the S32K358 (SPH-SHIM-072), from
/// the memory map of the S32K3xx reference manual, section 3.7, at the size of their AIPS slot:
/// LPUART6 and GMAC_0. An access above 8 KiB of the GMAC block gives a transfer error, so the area of
/// the GMAC is its 8 KiB of registers.
pub const TASK_PERIPHERAL_AREAS: [Area; 2] = [
    Area {
        base: 0x4034_0000,
        size: 0x4000,
    },
    Area {
        base: 0x4048_4000,
        size: 0x2000,
    },
];

/// The register blocks that the chip layer permits a safety task only to own (SPH-PORT-105): none.
pub const SAFETY_TASK_AREAS: [Area; 0] = [];

/// The areas of factory data that the chip layer permits a task to read (SPH-PORT-107): none.
pub const READ_ONLY_AREAS: [Area; 0] = [];

/// A pin of a peripheral: its MSCR index and value, and the input multiplexer that selects it, when
/// the signal is an input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PinFunction {
    /// The MSCR index of the pin.
    pub pin: u32,
    /// The MSCR value: the buffers and the output source.
    pub mscr: u32,
    /// The IMCR index and its source value, for an input signal.
    pub input: Option<(u32, u32)>,
}

/// A clock gate of MC_ME: the partition and the REQ number of the block (section 46.1.5, Table 263).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockGate {
    /// The partition, 0 to 2.
    pub partition: u32,
    /// The REQ number in the partition.
    pub request: u32,
}

/// A peripheral that a task can own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskPeripheral {
    /// The clock gate of the peripheral.
    pub clock: ClockGate,
    /// The pins of the peripheral, with their functions.
    pub pins: &'static [PinFunction],
    /// True for the GMAC, which needs the RMII selection and its RMII clocks (SPH-CHIP-S32K3-018,
    /// SPH-CHIP-S32K3-019).
    pub ethernet: bool,
    /// The divider word of the RMII clocks for the link of the board, after [`with_link`]
    /// (SPH-CHIP-S32K3-019, SPH-CHIP-S32K3-022).
    pub rmii_divider: Option<u32>,
}

/// LPUART6: TX on PTA16 (MSCR 16, source 5), RX on PTA15 (MSCR 15, IMCR 193, source 2) (section
/// 10.6, IO signal table and input multiplexing).
const LPUART6_PINS: [PinFunction; 2] = [
    PinFunction {
        pin: 16,
        mscr: MSCR_OBE | 5,
        input: None,
    },
    PinFunction {
        pin: 15,
        mscr: MSCR_IBE,
        input: Some((193, 2)),
    },
];

/// The peripherals that a task can own, by the name of the board declaration: LPUART6, and the GMAC
/// as `eth`, whose clock is REQ33 of partition 2 (SPH-CHIP-S32K3-016).
pub const TASK_PERIPHERALS: [(&str, TaskPeripheral); 2] = [
    (
        "lpuart6",
        TaskPeripheral {
            clock: ClockGate {
                partition: 1,
                request: 80,
            },
            pins: &LPUART6_PINS,
            ethernet: false,
            rmii_divider: None,
        },
    ),
    (
        "eth",
        TaskPeripheral {
            clock: ClockGate {
                partition: 2,
                request: 33,
            },
            pins: &GMAC_PINS,
            ethernet: true,
            rmii_divider: None,
        },
    ),
];

/// Gives the peripheral of a name, or `None` when the chip layer does not support it for a task
/// (SPH-PORT-026). The build evaluates it in a constant for each peripheral of the manifest.
pub const fn task_peripheral(name: &str) -> Option<TaskPeripheral> {
    let mut rest = TASK_PERIPHERALS.as_slice();
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one entry of `TASK_PERIPHERALS`.
    while let Some(((candidate, peripheral), tail)) = rest.split_first() {
        if same_name(candidate, name) {
            return Some(*peripheral);
        }
        rest = tail;
    }
    None
}

/// Gives `peripheral` with the VBUS sensing of the board declaration. No peripheral of the chip layer
/// is a USB peripheral, so a peripheral that states the sensing does not build (SPH-BLD-022).
pub const fn with_vbus_detect(
    peripheral: TaskPeripheral,
    vbus_detect: Option<bool>,
) -> Option<TaskPeripheral> {
    if vbus_detect.is_some() {
        return None;
    }
    Some(peripheral)
}

/// A pin of a peripheral that a board declaration states (SPH-PORT-070). The chip layer holds the pins
/// of each peripheral that a task can own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoardPin;

/// Gives the pin of a board entry. The chip layer accepts no pin of a board yet, so it gives `None`,
/// and a board that states a pin does not build (SPH-BLD-037).
pub const fn board_pin(_port: &str, _pin: u32, _function: u32, _output: &str) -> Option<BoardPin> {
    None
}

/// Gives `peripheral` with the pins that the board declaration states for it. The chip layer accepts
/// no pin of a board yet, so it accepts an empty list only (SPH-BLD-037).
pub const fn with_pins(
    peripheral: TaskPeripheral,
    pins: &'static [BoardPin],
) -> Option<TaskPeripheral> {
    if !pins.is_empty() {
        return None;
    }
    Some(peripheral)
}

/// Gives `peripheral` with the card detect switch of the board declaration. No peripheral of the chip
/// layer is a card controller, so a peripheral that states a switch does not build (SPH-BLD-025).
pub const fn with_card_detect(
    peripheral: TaskPeripheral,
    detect: Option<(&str, u32)>,
) -> Option<TaskPeripheral> {
    if detect.is_some() {
        return None;
    }
    Some(peripheral)
}

/// Gives `peripheral` with the link of the board declaration (SPH-PORT-084, SPH-CHIP-S32K3-022). The
/// GMAC takes a link of 10 or 100 Mbit/s with either duplex, and sets its RMII clocks from the speed;
/// it does not build without a link. Another peripheral takes no link.
pub const fn with_link(
    peripheral: TaskPeripheral,
    link: Option<(u32, bool)>,
) -> Option<TaskPeripheral> {
    let Some((speed_mbps, _full_duplex)) = link else {
        if peripheral.ethernet {
            return None;
        }
        return Some(peripheral);
    };
    if !peripheral.ethernet {
        return None;
    }
    let Some(divider) = rmii_divider(speed_mbps) else {
        return None;
    };
    let mut linked = peripheral;
    linked.rmii_divider = Some(divider);
    Some(linked)
}

/// Tells whether pin `pin` of `port` is a pin of one of `peripherals`. The kernel build evaluates it
/// for each chip select and each interrupt line (SPH-BLD-016, SPH-BLD-021).
pub const fn is_peripheral_pin(peripherals: &[TaskPeripheral], port: &str, pin: u32) -> bool {
    let Some(index) = crate::pins::pin_index(port, pin) else {
        return false;
    };
    let mut rest = peripherals;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one peripheral of `peripherals`.
    while let Some((peripheral, tail)) = rest.split_first() {
        let mut pins = peripheral.pins;
        // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one pin of the peripheral.
        while let Some((function, others)) = pins.split_first() {
            if function.pin == index {
                return true;
            }
            pins = others;
        }
        rest = tail;
    }
    false
}

/// True: the SIUL2 gives each pin its own MSCR register, and no task owns a whole port, so no task can
/// change the pin of another task (SPH-BLD-027).
pub const ISOLATES_EACH_PIN: bool = true;

/// Gives the pins of a port that a task holds. No task owns a port register on the S32K358, so it
/// gives none, and a restart puts back no pin (SPH-BLD-026).
pub const fn port_pins(_peripherals: &[TaskPeripheral], _counted: &[bool], _port: &str) -> u64 {
    0
}

/// A line of a shared interrupt controller. The chip layer supports none: an interrupt of a task is
/// its own line of the interrupt controller of the processor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InterruptLine;

/// Gives the setting of a line of a shared interrupt controller. The chip layer supports none, so a
/// manifest that names one does not build (SPH-BLD-021).
pub const fn interrupt_line(
    _controller: &str,
    _port: &str,
    _pin: u8,
    _edge: &str,
    _irq: u8,
) -> Option<InterruptLine> {
    None
}
