// @relation(SPH-CHIP-RP2350-006, SPH-CHIP-RP2350-007, SPH-CHIP-RP2350-015, SPH-PORT-026, SPH-PORT-027, SPH-BLD-016, SPH-BLD-021, SPH-BLD-022, SPH-BLD-025, SPH-BLD-026, SPH-BLD-027, SPH-BLD-033, SPH-PORT-084, SPH-SHIM-072, SPH-PORT-105, SPH-PORT-107, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The peripherals that a task of the RP2350 can own (SPH-PORT-026), and what the chip layer
//! prepares for each (SPH-CHIP-RP2350-006).
//!
//! The GPIO bank of the RP2350B has 48 pins, each with its own control register in IO_BANK0 and its
//! own pad register in PADS_BANK0. A task owns a group of four pins through a window of the control
//! registers: `gpio40_43` is the 32-byte window of GPIO40 to GPIO43, which the memory protection
//! unit can grant on its own. The owner drives a pin of its window with the output override of the
//! control register. The bank as a whole is `gpio`, which a controlled pin names.

use hs_sophron_shim_core::{Area, same_name};

/// The register blocks of the peripherals that a task may own on the RP2350 (SPH-SHIM-072), from
/// the address map of the RP2350 datasheet, section 2.2, at the size of their ACCESSCTRL endpoint:
/// SPI0, SPI1, UART0 and USBCTRL with its DPRAM. Also the 32-byte Non-secure doorbell windows of the
/// SIO of each core (SPH-CHIP-RP2350-015), and the control registers of the GPIO windows of IO_BANK0,
/// GPIO0_STATUS to GPIO47_CTRL, which hold no register of another function of the bank.
pub const TASK_PERIPHERAL_AREAS: [Area; 7] = [
    Area {
        base: 0x4008_0000,
        size: 0x8000,
    },
    Area {
        base: 0x4008_8000,
        size: 0x8000,
    },
    Area {
        base: 0x4007_0000,
        size: 0x8000,
    },
    Area {
        base: 0x5010_0000,
        size: 0x2_0000,
    },
    Area {
        base: 0xD002_0180,
        size: 0x20,
    },
    Area {
        base: 0xD000_0180,
        size: 0x20,
    },
    Area {
        base: 0x4002_8000,
        size: 0x180,
    },
];

/// The register blocks that the chip layer permits a safety task only to own (SPH-PORT-105): none.
pub const SAFETY_TASK_AREAS: [Area; 0] = [];

/// The areas of factory data that the chip layer permits a task to read (SPH-PORT-107): none.
pub const READ_ONLY_AREAS: [Area; 0] = [];

/// The number of pins of the GPIO bank of the RP2350B.
const BANK_PINS: u32 = 48;
/// The number of pins of a window of control registers: 32 bytes of 8 bytes for each pin.
const WINDOW_PINS: u32 = 4;

/// RESETS bits (RP2350 datasheet, section 7.5).
const RESET_USBCTRL: u32 = 1 << 28;
const RESET_UART0: u32 = 1 << 26;
const RESET_SPI1: u32 = 1 << 19;
const RESET_SPI0: u32 = 1 << 18;

/// GPIOn_CTRL FUNCSEL values: SPI (F1) and UART (F2).
const FUNCSEL_SPI: u8 = 1;
const FUNCSEL_UART: u8 = 2;

/// A pin of a peripheral, with its function.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PinFunction {
    /// The pin of the bank.
    pub pin: u8,
    /// The FUNCSEL value of its control register.
    pub function: u8,
    /// True for an input that needs the pull-up, such as the data input of a card.
    pub pull_up: bool,
}

const fn pin(pin: u8, function: u8, pull_up: bool) -> PinFunction {
    PinFunction {
        pin,
        function,
        pull_up,
    }
}

/// A peripheral that a task can own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskPeripheral {
    /// The RESETS bits of the peripheral; 0 for a window of control registers.
    pub reset: u32,
    /// The pins of the peripheral, with their functions.
    pub pins: &'static [PinFunction],
    /// For a window of control registers: its first pin.
    pub window: Option<u8>,
    /// True for the USB controller, which needs clk_usb and the VBUS sensing of the board
    /// (SPH-CHIP-RP2350-011, SPH-BLD-022).
    pub usb: bool,
    /// For the USB controller: true when the board connects VBUS to a VBUS detect input.
    pub vbus_detect: bool,
}

/// SPI1 on SCK GPIO30, TX GPIO31 and RX GPIO40, with the pull-up on RX.
const SPI1_PINS: [PinFunction; 3] = [
    pin(30, FUNCSEL_SPI, false),
    pin(31, FUNCSEL_SPI, false),
    pin(40, FUNCSEL_SPI, true),
];
/// SPI0 on RX GPIO16, SCK GPIO18 and TX GPIO19.
const SPI0_PINS: [PinFunction; 3] = [
    pin(16, FUNCSEL_SPI, true),
    pin(18, FUNCSEL_SPI, false),
    pin(19, FUNCSEL_SPI, false),
];
/// UART0 on TX GPIO0 and RX GPIO1.
const UART0_PINS: [PinFunction; 2] = [pin(0, FUNCSEL_UART, false), pin(1, FUNCSEL_UART, true)];

/// Each peripheral that the chip layer supports for a task, by the name of the board declaration.
/// A window of control registers `gpioN_M` is also supported, for N a multiple of 4 below 48 and M
/// equal to N + 3.
pub const TASK_PERIPHERALS: [&str; 6] = [
    "spi0",
    "spi1",
    "uart0",
    "usbctrl",
    "bell_to_core1",
    "bell_to_core0",
];

/// A window of the Non-secure doorbell registers of the SIO: no reset, no pin
/// (SPH-CHIP-RP2350-015).
const DOORBELL: TaskPeripheral = TaskPeripheral {
    reset: 0,
    pins: &[],
    window: None,
    usb: false,
    vbus_detect: false,
};

/// The fixed peripherals of [`TASK_PERIPHERALS`]. `bell_to_core1` is the window that a task of
/// core 0 owns, and `bell_to_core0` the window that a task of core 1 owns.
const FIXED: [(&str, TaskPeripheral); 6] = [
    ("bell_to_core1", DOORBELL),
    ("bell_to_core0", DOORBELL),
    (
        "spi0",
        TaskPeripheral {
            reset: RESET_SPI0,
            pins: &SPI0_PINS,
            window: None,
            usb: false,
            vbus_detect: false,
        },
    ),
    (
        "spi1",
        TaskPeripheral {
            reset: RESET_SPI1,
            pins: &SPI1_PINS,
            window: None,
            usb: false,
            vbus_detect: false,
        },
    ),
    (
        "uart0",
        TaskPeripheral {
            reset: RESET_UART0,
            pins: &UART0_PINS,
            window: None,
            usb: false,
            vbus_detect: false,
        },
    ),
    (
        "usbctrl",
        TaskPeripheral {
            reset: RESET_USBCTRL,
            pins: &[],
            window: None,
            usb: true,
            vbus_detect: false,
        },
    ),
];

/// Gives the peripheral of a name, or `None` when the chip layer does not support it for a task
/// (SPH-PORT-026). The build evaluates it in a constant for each peripheral of the manifest.
pub const fn task_peripheral(name: &str) -> Option<TaskPeripheral> {
    let mut rest = FIXED.as_slice();
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one entry of `FIXED`.
    while let Some(((candidate, peripheral), tail)) = rest.split_first() {
        if same_name(candidate, name) {
            return Some(*peripheral);
        }
        rest = tail;
    }
    let Some(first) = window_of(name) else {
        return None;
    };
    Some(TaskPeripheral {
        reset: 0,
        pins: &[],
        window: Some(first),
        usb: false,
        vbus_detect: false,
    })
}

/// Gives the first pin of a window name `gpioN_M`, or `None` for another name. N is a multiple of 4
/// below 48, and M is N + 3.
pub(crate) const fn window_of(name: &str) -> Option<u8> {
    let Some((b"gpio", rest)) = name.as_bytes().split_first_chunk::<4>() else {
        return None;
    };
    let Some((first, rest)) = number(rest) else {
        return None;
    };
    let Some((b'_', rest)) = rest.split_first() else {
        return None;
    };
    let Some((last, rest)) = number(rest) else {
        return None;
    };
    let aligned = first % WINDOW_PINS == 0 && first < BANK_PINS;
    let Some(expected) = first.checked_add(WINDOW_PINS - 1) else {
        return None;
    };
    if !rest.is_empty() || !aligned || last != expected {
        return None;
    }
    let [byte, 0, 0, 0] = first.to_le_bytes() else {
        return None;
    };
    Some(byte)
}

/// Reads a decimal number of one or two digits from the front of `bytes`.
const fn number(bytes: &[u8]) -> Option<(u32, &[u8])> {
    let Some((digit, rest)) = bytes.split_first() else {
        return None;
    };
    let Some(high) = digit_value(*digit) else {
        return None;
    };
    let Some((digit, tail)) = rest.split_first() else {
        return Some((high, rest));
    };
    let Some(low) = digit_value(*digit) else {
        return Some((high, rest));
    };
    // Two digits are at most 99, so the arithmetic cannot overflow.
    Some((high.saturating_mul(10).saturating_add(low), tail))
}

const fn digit_value(byte: u8) -> Option<u32> {
    let Some(value) = byte.checked_sub(b'0') else {
        return None;
    };
    if value > 9 {
        return None;
    }
    Some(u32::from_le_bytes([value, 0, 0, 0]))
}

/// Tells whether `port` names the GPIO bank or a window of it. The pins of each are numbered in the
/// bank, 0 to 47.
const fn is_bank(port: &str) -> bool {
    same_name(port, "gpio") || window_of(port).is_some()
}

/// Gives the number of pins of a GPIO port name: 48 for the bank `gpio` and for each window of it,
/// whose pins are numbered in the bank, and 0 for another name. The kernel build checks each pin of
/// the manifest against it (SPH-BLD-033).
pub const fn pin_count(port: &str) -> u32 {
    if is_bank(port) {
        return BANK_PINS;
    }
    0
}

/// Tells whether pin `pin` of the bank is a pin of one of `peripherals`. The kernel build evaluates
/// it for each chip select and each interrupt line (SPH-BLD-016, SPH-BLD-021).
pub const fn is_peripheral_pin(peripherals: &[TaskPeripheral], port: &str, pin: u32) -> bool {
    if !is_bank(port) {
        return false;
    }
    let mut rest = peripherals;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one peripheral of `peripherals`.
    while let Some((peripheral, tail)) = rest.split_first() {
        let mut pins = peripheral.pins;
        // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one pin of the peripheral.
        while let Some((function, others)) = pins.split_first() {
            if u32::from_le_bytes([function.pin, 0, 0, 0]) == pin {
                return true;
            }
            pins = others;
        }
        rest = tail;
    }
    false
}

/// Gives the bits of the pins of `port` that the peripherals of `peripherals` use, for each
/// peripheral whose entry in `counted` is true, as bits of the bank (SPH-BLD-026, SPH-BLD-027).
pub const fn port_pins(peripherals: &[TaskPeripheral], counted: &[bool], port: &str) -> u64 {
    let window = window_mask(port);
    let mut bits = 0;
    let mut rest = peripherals;
    let mut flags = counted;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one peripheral of `peripherals`.
    while let (Some((peripheral, tail)), Some((count, others))) =
        (rest.split_first(), flags.split_first())
    {
        if *count {
            bits |= pin_bits(peripheral.pins);
        }
        rest = tail;
        flags = others;
    }
    bits & window
}

/// Gives the bits of the bank that a port name covers: each pin for the bank, four pins for a
/// window, and none for another name.
const fn window_mask(port: &str) -> u64 {
    if same_name(port, "gpio") {
        return (1_u64 << BANK_PINS) - 1;
    }
    let Some(first) = window_of(port) else {
        return 0;
    };
    0b1111_u64 << first
}

/// Gives the bits of the bank of a list of pins.
const fn pin_bits(pins: &[PinFunction]) -> u64 {
    let mut bits = 0;
    let mut rest = pins;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one pin.
    while let Some((function, tail)) = rest.split_first() {
        if let Some(bit) = 1_u64.checked_shl(u32::from_le_bytes([function.pin, 0, 0, 0])) {
            bits |= bit;
        }
        rest = tail;
    }
    bits
}

/// True: each pin has its own control and pad register, so the chip layer can give one pin to one
/// task and the next pin to a task of another band (SPH-BLD-027).
pub const ISOLATES_EACH_PIN: bool = true;

/// Gives `peripheral` with the VBUS sensing of the board declaration. The USB controller needs the
/// sensing, and each other peripheral refuses it (SPH-BLD-022).
pub const fn with_vbus_detect(
    peripheral: TaskPeripheral,
    vbus_detect: Option<bool>,
) -> Option<TaskPeripheral> {
    let Some(detect) = vbus_detect else {
        if peripheral.usb {
            return None;
        }
        return Some(peripheral);
    };
    if !peripheral.usb {
        return None;
    }
    let mut sensed = peripheral;
    sensed.vbus_detect = detect;
    Some(sensed)
}

/// A pin of a peripheral that a board declaration states (SPH-PORT-070). The chip layer holds the pins of each peripheral that a task can own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoardPin;

/// Gives the pin of a board entry. The chip layer holds the pins of each peripheral that a task can own, so it gives `None`, and a board that states a pin does
/// not build (SPH-BLD-037).
pub const fn board_pin(_port: &str, _pin: u32, _function: u32, _output: &str) -> Option<BoardPin> {
    None
}

/// Gives `peripheral` with the pins that the board declaration states for it. The chip layer holds the pins of each peripheral that a task can own, so it accepts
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

/// Gives `peripheral` with the card detect switch of the board declaration. No peripheral of a task
/// is a card controller, so a peripheral that states a switch does not build (SPH-BLD-025).
pub const fn with_card_detect(
    peripheral: TaskPeripheral,
    detect: Option<(&str, u32)>,
) -> Option<TaskPeripheral> {
    if detect.is_some() {
        return None;
    }
    Some(peripheral)
}

/// Gives `peripheral` with the link of the board declaration. The chip has no network peripheral, so a peripheral that states a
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

/// Gives the RESETS bits of the peripherals of `peripherals` whose entry in `counted` is true
/// (SPH-CHIP-RP2350-007).
pub const fn reset_mask(peripherals: &[TaskPeripheral], counted: &[bool]) -> u32 {
    let mut bits = 0;
    let mut rest = peripherals;
    let mut flags = counted;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one peripheral of `peripherals`.
    while let (Some((peripheral, tail)), Some((count, others))) =
        (rest.split_first(), flags.split_first())
    {
        if *count {
            bits |= peripheral.reset;
        }
        rest = tail;
        flags = others;
    }
    bits
}
