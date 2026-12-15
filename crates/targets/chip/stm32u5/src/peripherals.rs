// @relation(SPH-PORT-026, SPH-PORT-027, SPH-PORT-070, SPH-CHIP-U5-009, SPH-CHIP-U5-013, SPH-CHIP-U5-015, SPH-CHIP-U5-016, SPH-CHIP-U5-017, SPH-CHIP-U5-018, SPH-CHIP-U5-026, SPH-BLD-016, SPH-BLD-026, SPH-BLD-027, SPH-SHIM-072, SPH-PORT-105, SPH-PORT-107, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The peripherals that a task can own, with the clock, the reset, the TZSC bits and the signals of
//! each (SPH-PORT-026). The board declaration states the pins, and the chip layer checks them
//! (SPH-PORT-070, SPH-CHIP-U5-013). The kernel enables the clocks and the pins of the peripherals that
//! the manifest gives to a task, and of no other (SPH-PORT-027).

use crate::pins::{
    AlternateFunction, BoardPin, Candidate, OutputType, Pin, Signal, covers_each_signal, port_of,
};
use hs_sophron_shim_core::{Area, same_name};

/// The register blocks of the peripherals that a task may own on the STM32U5 (SPH-SHIM-072), at
/// their Secure aliases from RM0456, table 6: GPIOB to GPIOI as one area, USART1, I2C2 and IWDG. No
/// area holds RCC, PWR, EXTI, GTZC, the flash interface, ICACHE or another register block of the
/// chip layer (SPH-CHIP-U5-017, SPH-CHIP-U5-026).
pub const TASK_PERIPHERAL_AREAS: [Area; 4] = [
    Area {
        base: 0x5202_0400,
        size: 0x2000,
    },
    Area {
        base: 0x5001_3800,
        size: 0x400,
    },
    Area {
        base: 0x5000_5800,
        size: 0x400,
    },
    Area {
        base: 0x5000_3000,
        size: 0x400,
    },
];

/// The register blocks that the chip layer permits a safety task only to own (SPH-PORT-105): none.
pub const SAFETY_TASK_AREAS: [Area; 0] = [];

/// The areas of factory data that the chip layer permits a task to read (SPH-PORT-107): none.
pub const READ_ONLY_AREAS: [Area; 0] = [];

/// The index of each GPIO port, in the order A to I.
const GPIOA: u8 = 0;
const GPIOB: u8 = 1;
const GPIOC: u8 = 2;
const GPIOD: u8 = 3;
const GPIOE: u8 = 4;
const GPIOF: u8 = 5;
const GPIOG: u8 = 6;
const GPIOH: u8 = 7;
const GPIOI: u8 = 8;

/// False: each GPIO register is open to privileged and unprivileged access, and the memory
/// protection gives a task all the pin registers of a GPIO port, so a task that owns a port can
/// change each pin of it (SPH-CHIP-U5-015, SPH-BLD-027).
pub const ISOLATES_EACH_PIN: bool = false;

/// The bits of the clock enable registers RCC_AHB2ENR1, RCC_APB1ENR1 and RCC_APB2ENR. Each reset bit
/// is at the position of the clock bit in RCC_AHB2RSTR1, RCC_APB1RSTR1 and RCC_APB2RSTR (RM0456,
/// section 11.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockEnables {
    /// The bits of RCC_AHB2ENR1: the GPIO ports.
    pub ahb2: u32,
    /// The bits of RCC_APB1ENR1.
    pub apb1: u32,
    /// The bits of RCC_APB2ENR.
    pub apb2: u32,
}

/// No clock.
pub(crate) const NO_CLOCK: ClockEnables = ClockEnables {
    ahb2: 0,
    apb1: 0,
    apb2: 0,
};

/// The bits of the TZSC configuration registers of one peripheral, at the same position in its
/// secure and its privilege register: GTZC1_TZSC_SECCFGR1 to SECCFGR3, then GTZC2_TZSC_SECCFGR1
/// (RM0456, sections 5.6 and 5.9).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TzscBits {
    /// The bits of GTZC1_TZSC_SECCFGR1 to SECCFGR3.
    pub gtzc1: [u32; 3],
    /// The bits of GTZC2_TZSC_SECCFGR1.
    pub gtzc2: u32,
}

/// No TZSC bit: a peripheral that is not securable, such as a GPIO port.
pub const NO_TZSC: TzscBits = TzscBits {
    gtzc1: [0; 3],
    gtzc2: 0,
};

/// The securable peripherals of the STM32U575 and the STM32U585 in each TZSC register, which the
/// chip layer makes Secure (SPH-CHIP-U5-009). Each other bit is reserved, or names a peripheral of
/// another line of the series (RM0456, table 4):
/// - GTZC1_TZSC_SECCFGR1: TIM2 to UCPD1, bits 0 to 19;
/// - GTZC1_TZSC_SECCFGR2: TIM1 to SAI2, bits 0 to 8;
/// - GTZC1_TZSC_SECCFGR3: MDF1 to RAMCFG, bits 0 to 22;
/// - GTZC2_TZSC_SECCFGR1: SPI3 to ADF1, bits 0 to 12, without the reserved bit 10.
///
/// The bits of AES, HASH, PKA and SAES make those peripherals Secure and privileged; the chip layer
/// uses none of them (SPH-CHIP-U5-001).
pub const SECURABLE: TzscBits = TzscBits {
    gtzc1: [0x000F_FFFF, 0x0000_01FF, 0x007F_FFFF],
    gtzc2: 0x0000_1BFF,
};

/// A peripheral that a task can own: the clock of its registers, its TZSC bits, the signals that its
/// pins carry, and the pins that the board declaration states (SPH-PORT-070, SPH-CHIP-U5-013).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskPeripheral {
    /// The clock of the peripheral registers.
    pub clock: ClockEnables,
    /// The bits of the reset registers that reset the peripheral, at the positions of the clock
    /// enable registers (SPH-CHIP-U5-016).
    pub reset: ClockEnables,
    /// The bits of the TZSC registers of the peripheral, which become unprivileged (SPH-CHIP-U5-009).
    pub tzsc: TzscBits,
    /// The signals of the peripheral: for each, the pins that can carry it.
    pub signals: &'static [Signal],
    /// The pins of the board for the peripheral, one for each signal, after [`with_pins`].
    pub pins: &'static [BoardPin],
    /// The index of a GPIO port, whose restart puts back the pins that its owner holds instead of a
    /// reset (SPH-SUP-011, SPH-CHIP-U5-016).
    pub gpio: Option<u8>,
}

/// One candidate pin of a signal.
const fn on(port: u8, number: u32, function: AlternateFunction) -> Candidate {
    Candidate {
        pin: Pin { port, number },
        function,
        output: None,
    }
}

/// One candidate pin of a signal that needs an open-drain output, such as a line of an I2C bus.
const fn open_drain(port: u8, number: u32, function: AlternateFunction) -> Candidate {
    Candidate {
        pin: Pin { port, number },
        function,
        output: Some(OutputType::OpenDrain),
    }
}

// The pins of USART1 that the chip layer accepts: TX PA9 and RX PA10 on AF7 (DS13086, table 28;
// SPH-CHIP-U5-018).
const USART1_TX: [Candidate; 1] = [on(GPIOA, 9, AlternateFunction::AF7)];
const USART1_RX: [Candidate; 1] = [on(GPIOA, 10, AlternateFunction::AF7)];

/// RCC_APB2ENR.USART1EN and RCC_APB2RSTR.USART1RST, bit 14 (RM0456, sections 11.8.27 and 11.8.35).
const APB2_USART1: u32 = 1 << 14;

/// USART1: its clock, its reset, USART1SEC and USART1PRIV in bit 3 of GTZC1_TZSC_SECCFGR2 and
/// PRIVCFGR2, and its two signals (SPH-CHIP-U5-018).
const USART1: TaskPeripheral = TaskPeripheral {
    clock: ClockEnables {
        ahb2: 0,
        apb1: 0,
        apb2: APB2_USART1,
    },
    reset: ClockEnables {
        ahb2: 0,
        apb1: 0,
        apb2: APB2_USART1,
    },
    tzsc: TzscBits {
        gtzc1: [0, 1 << 3, 0],
        gtzc2: 0,
    },
    signals: &[&USART1_TX, &USART1_RX],
    pins: &[],
    gpio: None,
};

// The pins of I2C2 that the chip layer accepts, each on AF4 with an open-drain output: SCL PB10, PF1
// or PH4, SDA PB11, PF0 or PH5 (DS13086, table 28; SPH-CHIP-U5-026).
const I2C2_SCL: [Candidate; 3] = [
    open_drain(GPIOB, 10, AlternateFunction::AF4),
    open_drain(GPIOF, 1, AlternateFunction::AF4),
    open_drain(GPIOH, 4, AlternateFunction::AF4),
];
const I2C2_SDA: [Candidate; 3] = [
    open_drain(GPIOB, 11, AlternateFunction::AF4),
    open_drain(GPIOF, 0, AlternateFunction::AF4),
    open_drain(GPIOH, 5, AlternateFunction::AF4),
];

/// RCC_APB1ENR1.I2C2EN and RCC_APB1RSTR1.I2C2RST, bit 22 (RM0456, sections 11.8.25 and 11.8.33).
const APB1_I2C2: u32 = 1 << 22;
/// I2C2SEC and I2C2PRIV, bit 14 of GTZC1_TZSC_SECCFGR1 and PRIVCFGR1 (RM0456, sections 5.6.2 and
/// 5.6.5).
const TZSC1_I2C2: u32 = 1 << 14;

/// I2C2: its clock, its reset, its TZSC bit and its two signals (SPH-CHIP-U5-026).
const I2C2: TaskPeripheral = TaskPeripheral {
    clock: ClockEnables {
        ahb2: 0,
        apb1: APB1_I2C2,
        apb2: 0,
    },
    reset: ClockEnables {
        ahb2: 0,
        apb1: APB1_I2C2,
        apb2: 0,
    },
    tzsc: TzscBits {
        gtzc1: [TZSC1_I2C2, 0, 0],
        gtzc2: 0,
    },
    signals: &[&I2C2_SCL, &I2C2_SDA],
    pins: &[],
    gpio: None,
};

/// IWDG: it runs from LSI, which it starts itself, and has no clock enable bit and no reset bit
/// (RM0456, section 61.4). IWDGSEC and IWDGPRIV are bit 7 of GTZC1_TZSC_SECCFGR1 and PRIVCFGR1
/// (SPH-CHIP-U5-017). A restart of its owner resets nothing for it.
const IWDG: TaskPeripheral = TaskPeripheral {
    clock: NO_CLOCK,
    reset: NO_CLOCK,
    tzsc: TzscBits {
        gtzc1: [1 << 7, 0, 0],
        gtzc2: 0,
    },
    signals: &[],
    pins: &[],
    gpio: None,
};

/// A GPIO port that a task owns: its clock, and no pin of a peripheral. A GPIO port is not securable
/// through the TZSC, so it has no TZSC bit.
const fn gpio_port(index: u8) -> TaskPeripheral {
    TaskPeripheral {
        clock: ClockEnables {
            ahb2: port_clock(Pin {
                port: index,
                number: 0,
            }),
            apb1: 0,
            apb2: 0,
        },
        reset: NO_CLOCK,
        tzsc: NO_TZSC,
        signals: &[],
        pins: &[],
        gpio: Some(index),
    }
}

/// Each peripheral that the chip layer supports for a task, by the name of the board declaration.
/// GPIOA holds the SWD pins, so no task owns it.
pub const TASK_PERIPHERALS: [(&str, TaskPeripheral); 11] = [
    ("gpiob", gpio_port(GPIOB)),
    ("gpioc", gpio_port(GPIOC)),
    ("gpiod", gpio_port(GPIOD)),
    ("gpioe", gpio_port(GPIOE)),
    ("gpiof", gpio_port(GPIOF)),
    ("gpiog", gpio_port(GPIOG)),
    ("gpioh", gpio_port(GPIOH)),
    ("gpioi", gpio_port(GPIOI)),
    ("usart1", USART1),
    ("i2c2", I2C2),
    ("iwdg", IWDG),
];

/// Gives `peripheral` with the pins that the board declaration states for it, or `None` when the
/// pins do not give each signal of the peripheral exactly one pin with its alternate function
/// (SPH-CHIP-U5-013, SPH-BLD-037). The build evaluates it in a constant for each peripheral of the
/// manifest.
pub const fn with_pins(
    peripheral: TaskPeripheral,
    pins: &'static [BoardPin],
) -> Option<TaskPeripheral> {
    if !covers_each_signal(peripheral.signals, pins) {
        return None;
    }
    let mut placed = peripheral;
    placed.pins = pins;
    Some(placed)
}

/// Gives `peripheral` when the board declaration states no VBUS sensing: the chip layer supports no
/// USB peripheral for a task, so a statement of the sensing gives `None` (SPH-BLD-022).
pub const fn with_vbus_detect(
    peripheral: TaskPeripheral,
    vbus_detect: Option<bool>,
) -> Option<TaskPeripheral> {
    if vbus_detect.is_some() {
        return None;
    }
    Some(peripheral)
}

/// Gives `peripheral` when the board declaration states no card detect switch: the chip layer
/// supports no card controller for a task, so a switch gives `None` (SPH-BLD-025).
pub const fn with_card_detect(
    peripheral: TaskPeripheral,
    detect: Option<(&str, u32)>,
) -> Option<TaskPeripheral> {
    if detect.is_some() {
        return None;
    }
    Some(peripheral)
}

/// Gives `peripheral` when the board declaration states no link: the chip layer supports no network
/// peripheral for a task, so a link gives `None` (SPH-PORT-084).
pub const fn with_link(
    peripheral: TaskPeripheral,
    link: Option<(u32, bool)>,
) -> Option<TaskPeripheral> {
    if link.is_some() {
        return None;
    }
    Some(peripheral)
}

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

/// Gives the number of pins of GPIO port `port`: 16 for each port GPIOA to GPIOI, and 0 for a name
/// that is not such a port. The kernel build checks each pin that the manifest names against it
/// (SPH-BLD-033).
pub const fn pin_count(port: &str) -> u32 {
    if port_of(port).is_some() {
        return 16;
    }
    0
}

/// Tells whether pin `pin` of GPIO port `port` is a pin of one of `peripherals`. The kernel build
/// evaluates it in a constant for each chip select and each interrupt line of the system
/// (SPH-BLD-016, SPH-BLD-021).
pub const fn is_peripheral_pin(peripherals: &[TaskPeripheral], port: &str, pin: u32) -> bool {
    let Some(base) = port_of(port) else {
        return false;
    };
    let Some(bit) = 1_u64.checked_shl(pin) else {
        return false;
    };
    let mut rest = peripherals;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one peripheral of `peripherals`.
    while let Some((peripheral, tail)) = rest.split_first() {
        if peripheral_pins(peripheral, base) & bit != 0 {
            return true;
        }
        rest = tail;
    }
    false
}

/// Gives the bits of the pins of port `port` that the peripherals of `peripherals` use, for each
/// peripheral whose entry in `counted` is true. The kernel build evaluates it in a constant for each
/// GPIO port of a task (SPH-BLD-026, SPH-BLD-027).
pub const fn port_pins(peripherals: &[TaskPeripheral], counted: &[bool], port: &str) -> u64 {
    let Some(base) = port_of(port) else {
        return 0;
    };
    let mut bits = 0;
    let mut rest = peripherals;
    let mut flags = counted;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one peripheral of `peripherals`.
    while let (Some((peripheral, tail)), Some((count, others))) =
        (rest.split_first(), flags.split_first())
    {
        if *count {
            bits |= peripheral_pins(peripheral, base);
        }
        rest = tail;
        flags = others;
    }
    bits
}

/// Gives the bits of the pins of the port of index `base` that one peripheral uses.
const fn peripheral_pins(peripheral: &TaskPeripheral, base: u8) -> u64 {
    let mut bits = 0;
    let mut pins = peripheral.pins;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one pin of the peripheral.
    while let Some((alternate, others)) = pins.split_first() {
        bits |= pin_bit(alternate.pin, base);
        pins = others;
    }
    bits
}

/// Gives the bit of a pin when it is on the port of index `base`, else no bit.
const fn pin_bit(pin: Pin, base: u8) -> u64 {
    if pin.port != base {
        return 0;
    }
    let Some(bit) = 1_u64.checked_shl(pin.number) else {
        return 0;
    };
    bit
}

/// The clock bit of the GPIO port of a pin in RCC_AHB2ENR1, at the position of the port index
/// (RM0456, section 11.8.30).
pub(crate) const fn port_clock(pin: Pin) -> u32 {
    let Some(bit) = 1_u32.checked_shl(crate::pins::wide(pin.port)) else {
        return 0;
    };
    bit
}

/// The bits of the reset registers of the clock controller for a peripheral: its own bits, and not
/// those of the GPIO ports of its pins (SPH-CHIP-U5-016).
pub const fn reset_bits(peripheral: &TaskPeripheral) -> ClockEnables {
    peripheral.reset
}

/// Gives the clocks of the peripherals of the tasks and of the GPIO ports of their pins, and no
/// other clock (SPH-PORT-027).
pub const fn clock_enables(peripherals: &[TaskPeripheral]) -> ClockEnables {
    let mut enables = NO_CLOCK;
    let mut rest = peripherals;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one peripheral of `peripherals`.
    while let Some((peripheral, tail)) = rest.split_first() {
        enables.ahb2 |= peripheral.clock.ahb2;
        enables.apb1 |= peripheral.clock.apb1;
        enables.apb2 |= peripheral.clock.apb2;
        let mut pins = peripheral.pins;
        // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one pin of the peripheral.
        while let Some((alternate, others)) = pins.split_first() {
            enables.ahb2 |= port_clock(alternate.pin);
            pins = others;
        }
        rest = tail;
    }
    enables
}

/// Gives the privilege bits of the TZSC registers: each securable peripheral is privileged, except
/// each peripheral of `peripherals`, which a task owns (SPH-CHIP-U5-009).
pub const fn tzsc_privilege(peripherals: &[TaskPeripheral]) -> TzscBits {
    let [mut first, mut second, mut third] = SECURABLE.gtzc1;
    let mut gtzc2 = SECURABLE.gtzc2;
    let mut rest = peripherals;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one peripheral of `peripherals`.
    while let Some((peripheral, tail)) = rest.split_first() {
        let [owned_first, owned_second, owned_third] = peripheral.tzsc.gtzc1;
        first &= !owned_first;
        second &= !owned_second;
        third &= !owned_third;
        gtzc2 &= !peripheral.tzsc.gtzc2;
        rest = tail;
    }
    TzscBits {
        gtzc1: [first, second, third],
        gtzc2,
    }
}

#[cfg(test)]
mod tests;
