// @relation(SPH-CHIP-L4-021, SPH-CHIP-L4-004, SPH-CHIP-L4-022, SPH-CHIP-L4-023, SPH-CHIP-L4-006, SPH-CHIP-L4-025, SPH-CHIP-L4-026, SPH-CHIP-L4-028, SPH-CHIP-L4-032, SPH-CHIP-L4-033, SPH-CHIP-L4-034, SPH-CHIP-L4-024, SPH-CHIP-L4-029, SPH-PORT-026, SPH-PORT-027, SPH-PORT-070, SPH-PORT-105, SPH-PORT-107, SPH-SHIM-072, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The peripherals that a task can own, with the clock, the reset and the signals of each
//! (SPH-PORT-026). The board declaration states the pins, and the chip layer checks them
//! (SPH-CHIP-L4-023). Before the first task starts, the chip layer resets each peripheral of the tasks,
//! and enables its clock and the clock of the GPIO port of each of its pins, and of no other
//! (SPH-CHIP-L4-006, SPH-CHIP-L4-022). Each address and bit is from RM0394 Rev 5.

use crate::pins::{
    AlternateFunction, BoardPin, Candidate, GPIOA, GPIOB, GPIOC, GPIOH, OutputType, Pin, Signal,
    carries, covers_each_signal, port_of, wide,
};
use hs_sophron_shim_core::{Area, same_name};

/// The register blocks that a task may own (SPH-CHIP-L4-021, SPH-SHIM-072): GPIOA to GPIOC, GPIOH,
/// USART1, USART2, DMA1, I2C1, CAN1, IWDG, the ADC (SPH-CHIP-L4-025), the RTC (SPH-CHIP-L4-032), the flash interface
/// (SPH-CHIP-L4-033), the factory data of system memory (SPH-CHIP-L4-034) and the bootloader record
/// region (SPH-CHIP-L4-004). No area holds RCC, PWR, EXTI, SYSCFG or TIM2 (RM0394, table 2).
pub const TASK_PERIPHERAL_AREAS: [Area; 15] = [
    Area {
        base: 0x4800_0000,
        size: 0x400,
    },
    Area {
        base: 0x4800_0400,
        size: 0x400,
    },
    Area {
        base: 0x4800_0800,
        size: 0x400,
    },
    Area {
        base: 0x4800_1C00,
        size: 0x400,
    },
    Area {
        base: 0x4001_3800,
        size: 0x400,
    },
    Area {
        base: 0x4000_4400,
        size: 0x400,
    },
    Area {
        base: 0x4002_0000,
        size: 0x400,
    },
    Area {
        base: 0x4000_5400,
        size: 0x400,
    },
    Area {
        base: 0x4000_6400,
        size: 0x400,
    },
    Area {
        base: 0x4000_3000,
        size: 0x400,
    },
    Area {
        base: 0x5004_0000,
        size: 0x400,
    },
    Area {
        base: 0x4000_2800,
        size: 0x400,
    },
    Area {
        base: 0x4002_2000,
        size: 0x400,
    },
    Area {
        base: 0x1FFF_7500,
        size: 0x100,
    },
    Area {
        base: 0x2000_0000,
        size: 0x100,
    },
];

/// The task areas that the chip layer permits a safety task only to own (SPH-PORT-105): the RTC
/// (SPH-CHIP-L4-032) and the flash interface (SPH-CHIP-L4-033). Each also lies in
/// [`TASK_PERIPHERAL_AREAS`].
pub const SAFETY_TASK_AREAS: [Area; 2] = [
    Area {
        base: 0x4000_2800,
        size: 0x400,
    },
    Area {
        base: 0x4002_2000,
        size: 0x400,
    },
];

/// The task areas that the chip layer permits a task to read and not to write (SPH-PORT-107): the
/// factory calibration area (SPH-CHIP-L4-034). It also lies in [`TASK_PERIPHERAL_AREAS`].
pub const READ_ONLY_AREAS: [Area; 1] = [Area {
    base: 0x1FFF_7500,
    size: 0x100,
}];

/// False: the memory protection unit gives a task all the pin registers of a GPIO port, so a task that
/// owns a port can change each pin of it (SPH-BLD-027).
pub const ISOLATES_EACH_PIN: bool = false;

/// The bits of the clock enable registers RCC_AHB1ENR, RCC_AHB2ENR, RCC_APB1ENR1 and RCC_APB2ENR. Each
/// reset bit is at the position of its clock bit in RCC_AHB1RSTR, RCC_AHB2RSTR, RCC_APB1RSTR1 and
/// RCC_APB2RSTR (RM0394, sections 6.4.9 to 6.4.20).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockEnables {
    /// The bits of RCC_AHB1ENR: DMA1.
    pub ahb1: u32,
    /// The bits of RCC_AHB2ENR: the GPIO ports and the ADC.
    pub ahb2: u32,
    /// The bits of RCC_APB1ENR1.
    pub apb1: u32,
    /// The bits of RCC_APB2ENR.
    pub apb2: u32,
}

/// No clock.
pub const NO_CLOCK: ClockEnables = ClockEnables {
    ahb1: 0,
    ahb2: 0,
    apb1: 0,
    apb2: 0,
};

/// RCC_AHB1ENR.DMA1EN and RCC_AHB1RSTR.DMA1RST, bit 0 (RM0394, sections 6.4.9 and 6.4.15).
pub const AHB1_DMA1: u32 = 1;
/// RCC_APB2ENR.USART1EN and RCC_APB2RSTR.USART1RST, bit 14 (RM0394, sections 6.4.14 and 6.4.20).
pub const APB2_USART1: u32 = 1 << 14;
/// RCC_APB1ENR1.USART2EN and RCC_APB1RSTR1.USART2RST, bit 17 (RM0394, sections 6.4.12 and 6.4.18).
pub const APB1_USART2: u32 = 1 << 17;
/// RCC_APB1ENR1.I2C1EN and RCC_APB1RSTR1.I2C1RST, bit 21 (RM0394, sections 6.4.12 and 6.4.18).
pub const APB1_I2C1: u32 = 1 << 21;
/// RCC_APB1ENR1.CAN1EN and RCC_APB1RSTR1.CAN1RST, bit 25.
pub const APB1_CAN1: u32 = 1 << 25;
/// RCC_AHB2ENR.ADCEN and RCC_AHB2RSTR.ADCRST, bit 13 (RM0394, sections 6.4.10 and 6.4.16).
pub const AHB2_ADC: u32 = 1 << 13;

/// RCC_CCIPR.USART1SEL, bits 1:0: 00 selects PCLK2 (RM0394, section 6.4.27).
pub const CCIPR_USART1SEL: u32 = 0b11;
/// RCC_CCIPR.USART2SEL, bits 3:2: 00 selects PCLK1.
pub const CCIPR_USART2SEL: u32 = 0b11 << 2;
/// The kernel clock of USART1 and USART2: PCLK2 and PCLK1, each 80 MHz, because each APB prescaler
/// divides by 1 (SPH-CHIP-L4-024). A driver computes its baud rate divider from it.
pub const USART_KERNEL_HZ: u32 = crate::clocks::SYSCLK_HZ;
/// RCC_CCIPR.I2C1SEL, bits 13:12.
pub const CCIPR_I2C1SEL: u32 = 0b11 << 12;
/// RCC_CCIPR.I2C1SEL = 10: the HSI16 (SPH-CHIP-L4-024).
pub const I2C1SEL_HSI16: u32 = 0b10 << 12;
/// RCC_CCIPR.ADCSEL, bits 29:28: 00 gives the ADC no clock (RM0394, section 6.4.27).
pub const CCIPR_ADCSEL: u32 = 0b11 << 28;
/// RCC_CCIPR.ADCSEL = 11: SYSCLK (SPH-CHIP-L4-025).
pub const ADCSEL_SYSCLK: u32 = 0b11 << 28;

/// The kernel clock that a peripheral needs from RCC_CCIPR, set before the first task starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KernelClock {
    /// The bits of RCC_CCIPR to clear.
    pub clear: u32,
    /// The bits of RCC_CCIPR to set.
    pub set: u32,
    /// True when the kernel clock is the HSI16, which then runs (RCC_CR.HSION).
    pub hsi16: bool,
}

/// The kernel clock of a peripheral with no kernel clock selection.
pub const NO_KERNEL_CLOCK: KernelClock = KernelClock {
    clear: 0,
    set: 0,
    hsi16: false,
};

/// A peripheral that a task can own: the clock of its registers, its reset, its kernel clock, the
/// signals that its pins carry, and the pins that the board declaration states (SPH-PORT-070).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskPeripheral {
    /// The clock of the peripheral registers.
    pub clock: ClockEnables,
    /// The bits of the reset registers that reset the peripheral, at the positions of the clock bits
    /// (SPH-CHIP-L4-006).
    pub reset: ClockEnables,
    /// The kernel clock of the peripheral.
    pub kernel: KernelClock,
    /// The signals of the peripheral: for each, the pins that can carry it.
    pub signals: &'static [Signal],
    /// The pins of the board for the peripheral, one for each signal, after [`with_pins`].
    pub pins: &'static [BoardPin],
    /// The index of a GPIO port, whose restart puts back the pins that its owner holds instead of a
    /// reset (SPH-SUP-011).
    pub gpio: Option<u8>,
    /// True for the ADC: each pin is an analog input, the board states any number of them, and each
    /// takes analog mode (SPH-CHIP-L4-025, SPH-CHIP-L4-026).
    pub analog: bool,
}

/// One candidate pin of a signal that accepts either output stage.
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

// The pins of USART1 on the package: TX PA9 or PB6, RX PA10 or PB7, on AF7 (DS11453, table 16).
const USART1_TX: [Candidate; 2] = [
    on(GPIOA, 9, AlternateFunction::AF7),
    on(GPIOB, 6, AlternateFunction::AF7),
];
const USART1_RX: [Candidate; 2] = [
    on(GPIOA, 10, AlternateFunction::AF7),
    on(GPIOB, 7, AlternateFunction::AF7),
];
// The pins of USART2 on the package: TX PA2 on AF7, RX PA3 on AF7 or PA15 on AF3 (DS11453, table 16).
const USART2_TX: [Candidate; 1] = [on(GPIOA, 2, AlternateFunction::AF7)];
const USART2_RX: [Candidate; 2] = [
    on(GPIOA, 3, AlternateFunction::AF7),
    on(GPIOA, 15, AlternateFunction::AF3),
];
// The pins of I2C1 on the package, open-drain on AF4: SCL PA9, PB6 or PB8, SDA PA10, PB7 or PB9
// (DS11453, table 16).
const I2C1_SCL: [Candidate; 3] = [
    open_drain(GPIOA, 9, AlternateFunction::AF4),
    open_drain(GPIOB, 6, AlternateFunction::AF4),
    open_drain(GPIOB, 8, AlternateFunction::AF4),
];
const I2C1_SDA: [Candidate; 3] = [
    open_drain(GPIOA, 10, AlternateFunction::AF4),
    open_drain(GPIOB, 7, AlternateFunction::AF4),
    open_drain(GPIOB, 9, AlternateFunction::AF4),
];
// The pins of CAN1 on the package: RX PA11 or PB8, TX PA12 or PB9, on AF9 (DS11453, table 17).
const CAN1_RX: [Candidate; 2] = [
    on(GPIOA, 11, AlternateFunction::AF9),
    on(GPIOB, 8, AlternateFunction::AF9),
];
const CAN1_TX: [Candidate; 2] = [
    on(GPIOA, 12, AlternateFunction::AF9),
    on(GPIOB, 9, AlternateFunction::AF9),
];

/// A peripheral of the bus APB1, APB2 or AHB1 with the clock and reset bits `bits`.
const fn on_bus(
    clock: ClockEnables,
    kernel: KernelClock,
    signals: &'static [Signal],
) -> TaskPeripheral {
    TaskPeripheral {
        clock,
        reset: clock,
        kernel,
        signals,
        pins: &[],
        gpio: None,
        analog: false,
    }
}

/// USART1 with PCLK2 as its kernel clock (RCC_CCIPR.USART1SEL = 00).
const USART1: TaskPeripheral = on_bus(
    ClockEnables {
        ahb1: 0,
        ahb2: 0,
        apb1: 0,
        apb2: APB2_USART1,
    },
    KernelClock {
        clear: CCIPR_USART1SEL,
        set: 0,
        hsi16: false,
    },
    &[&USART1_TX, &USART1_RX],
);

/// USART2 with PCLK1 as its kernel clock (RCC_CCIPR.USART2SEL = 00).
const USART2: TaskPeripheral = on_bus(
    ClockEnables {
        ahb1: 0,
        ahb2: 0,
        apb1: APB1_USART2,
        apb2: 0,
    },
    KernelClock {
        clear: CCIPR_USART2SEL,
        set: 0,
        hsi16: false,
    },
    &[&USART2_TX, &USART2_RX],
);

/// DMA1, for a driver task that owns the engine whole (SPH-PORT-045). It has no pin.
const DMA1: TaskPeripheral = on_bus(
    ClockEnables {
        ahb1: AHB1_DMA1,
        ahb2: 0,
        apb1: 0,
        apb2: 0,
    },
    NO_KERNEL_CLOCK,
    &[],
);

/// I2C1 with the HSI16 as its kernel clock (SPH-CHIP-L4-024).
const I2C1: TaskPeripheral = on_bus(
    ClockEnables {
        ahb1: 0,
        ahb2: 0,
        apb1: APB1_I2C1,
        apb2: 0,
    },
    KernelClock {
        clear: CCIPR_I2C1SEL,
        set: I2C1SEL_HSI16,
        hsi16: true,
    },
    &[&I2C1_SCL, &I2C1_SDA],
);

/// CAN1, which runs from PCLK1.
const CAN1: TaskPeripheral = on_bus(
    ClockEnables {
        ahb1: 0,
        ahb2: 0,
        apb1: APB1_CAN1,
        apb2: 0,
    },
    NO_KERNEL_CLOCK,
    &[&CAN1_RX, &CAN1_TX],
);

/// IWDG: it runs from the LSI, and has no clock enable bit and no reset bit (RM0394, section 6.2.12;
/// SPH-CHIP-L4-021). A restart of its owner resets nothing for it, and an independent watchdog that
/// earlier code started keeps running.
const IWDG: TaskPeripheral = on_bus(NO_CLOCK, NO_KERNEL_CLOCK, &[]);

// The analog inputs of the ADC on the package: PA0 to PA7 (ADC1_IN5 to ADC1_IN12), PB0 and PB1
// (ADC1_IN15 and ADC1_IN16), each with the function 0 (DS11453, table 15; SPH-CHIP-L4-026).
const ADC_INPUTS: [Candidate; 10] = [
    on(GPIOA, 0, AlternateFunction::ANALOG),
    on(GPIOA, 1, AlternateFunction::ANALOG),
    on(GPIOA, 2, AlternateFunction::ANALOG),
    on(GPIOA, 3, AlternateFunction::ANALOG),
    on(GPIOA, 4, AlternateFunction::ANALOG),
    on(GPIOA, 5, AlternateFunction::ANALOG),
    on(GPIOA, 6, AlternateFunction::ANALOG),
    on(GPIOA, 7, AlternateFunction::ANALOG),
    on(GPIOB, 0, AlternateFunction::ANALOG),
    on(GPIOB, 1, AlternateFunction::ANALOG),
];

/// The ADC with SYSCLK as its kernel clock, and its analog inputs (SPH-CHIP-L4-025, SPH-CHIP-L4-026).
const ADC: TaskPeripheral = TaskPeripheral {
    clock: ClockEnables {
        ahb1: 0,
        ahb2: AHB2_ADC,
        apb1: 0,
        apb2: 0,
    },
    reset: ClockEnables {
        ahb1: 0,
        ahb2: AHB2_ADC,
        apb1: 0,
        apb2: 0,
    },
    kernel: KernelClock {
        clear: CCIPR_ADCSEL,
        set: ADCSEL_SYSCLK,
        hsi16: false,
    },
    signals: &[&ADC_INPUTS],
    pins: &[],
    gpio: None,
    analog: true,
};

/// The bootloader record region: RAM, with no clock, no reset and no pin (SPH-CHIP-L4-004).
const BOOT_RECORDS: TaskPeripheral = on_bus(NO_CLOCK, NO_KERNEL_CLOCK, &[]);

/// The RTC block, for a write of the backup registers (SPH-CHIP-L4-032). The chip layer enables its
/// APB clock at start (`backup::open_backup_domain`); it has no reset bit in RCC, and a reset of the
/// backup domain would erase the backup registers, so a restart of its owner resets nothing.
const RTC: TaskPeripheral = on_bus(NO_CLOCK, NO_KERNEL_CLOCK, &[]);

/// The flash interface, for a program or an erase of the flash (SPH-CHIP-L4-033). Its clock is on after each reset, and
/// FLASHRST acts only while the flash is in power down (RM0394, sections 6.4.9 and 6.4.15), so a
/// restart of its owner resets nothing.
const FLASH: TaskPeripheral = on_bus(NO_CLOCK, NO_KERNEL_CLOCK, &[]);

/// The factory data of system memory, for example VREFINT_CAL (SPH-CHIP-L4-034). It is memory, with
/// no clock, no reset and no pin.
const CALIBRATION: TaskPeripheral = on_bus(NO_CLOCK, NO_KERNEL_CLOCK, &[]);

/// A GPIO port that a task owns: its clock, and no pin of a peripheral. A restart puts back the pins
/// that its owner holds (SPH-SUP-011).
const fn gpio_port(index: u8) -> TaskPeripheral {
    TaskPeripheral {
        clock: ClockEnables {
            ahb1: 0,
            ahb2: port_clock(Pin {
                port: index,
                number: 0,
            }),
            apb1: 0,
            apb2: 0,
        },
        reset: NO_CLOCK,
        kernel: NO_KERNEL_CLOCK,
        signals: &[],
        pins: &[],
        gpio: Some(index),
        analog: false,
    }
}

/// Each peripheral that the chip layer supports for a task, by the name of the board declaration
/// (SPH-CHIP-L4-021).
pub const TASK_PERIPHERALS: [(&str, TaskPeripheral); 15] = [
    ("gpioa", gpio_port(GPIOA)),
    ("gpiob", gpio_port(GPIOB)),
    ("gpioc", gpio_port(GPIOC)),
    ("gpioh", gpio_port(GPIOH)),
    ("usart1", USART1),
    ("usart2", USART2),
    ("dma1", DMA1),
    ("i2c1", I2C1),
    ("can1", CAN1),
    ("iwdg", IWDG),
    ("adc", ADC),
    ("rtc", RTC),
    ("flash_interface", FLASH),
    ("calibration", CALIBRATION),
    ("boot_records", BOOT_RECORDS),
];

/// Gives `peripheral` with the pins that the board declaration states for it, or `None` when the
/// pins do not give each signal of the peripheral exactly one pin with its alternate function
/// (SPH-CHIP-L4-023, SPH-BLD-037). For the ADC, each pin shall be one of its analog inputs, and the
/// board states one pin or more (SPH-CHIP-L4-026).
pub const fn with_pins(
    peripheral: TaskPeripheral,
    pins: &'static [BoardPin],
) -> Option<TaskPeripheral> {
    let accepted = if peripheral.analog {
        !pins.is_empty() && each_carried(peripheral.signals, pins)
    } else {
        covers_each_signal(peripheral.signals, pins)
    };
    if !accepted {
        return None;
    }
    let mut placed = peripheral;
    placed.pins = pins;
    Some(placed)
}

/// Tells whether a signal of `signals` carries each pin of `pins`.
const fn each_carried(signals: &[Signal], pins: &[BoardPin]) -> bool {
    let mut rest = pins;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one pin of `pins`.
    while let Some((pin, tail)) = rest.split_first() {
        if !carried(signals, pin) {
            return false;
        }
        rest = tail;
    }
    true
}

/// Tells whether a signal of `signals` carries `pin`.
const fn carried(signals: &[Signal], pin: &BoardPin) -> bool {
    let mut rest = signals;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one signal of `signals`.
    while let Some((signal, tail)) = rest.split_first() {
        if carries(signal, pin) {
            return true;
        }
        rest = tail;
    }
    false
}

/// Gives `peripheral` when the board declaration states no VBUS sensing: the chip layer supports no
/// USB peripheral for a task (SPH-BLD-022).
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
/// supports no card controller for a task (SPH-BLD-025).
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
/// peripheral for a task (SPH-PORT-084).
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
/// (SPH-PORT-026, SPH-CHIP-L4-021).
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

/// Gives the number of pins of GPIO port `port`: 16 for each port with a pin on the package, and 0
/// for another name. The kernel build checks each pin that the manifest names against it
/// (SPH-BLD-033). The package has only some pins of GPIOC and GPIOH; the board names the pin, and
/// [`board_pin`](crate::board_pin) checks it against the package.
pub const fn pin_count(port: &str) -> u32 {
    if port_of(port).is_some() {
        return 16;
    }
    0
}

/// Tells whether pin `pin` of GPIO port `port` is a pin of one of `peripherals` (SPH-BLD-016,
/// SPH-BLD-021).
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
/// peripheral whose entry in `counted` is true (SPH-BLD-026, SPH-BLD-027).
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

/// The clock bit of the GPIO port of a pin in RCC_AHB2ENR, at the position of the port index:
/// GPIOAEN is bit 0, GPIOHEN bit 7 (RM0394, section 6.4.16).
pub const fn port_clock(pin: Pin) -> u32 {
    let Some(bit) = 1_u32.checked_shl(wide(pin.port)) else {
        return 0;
    };
    bit
}

/// Gives the clocks of the peripherals of the tasks and of the GPIO ports of their pins, and no
/// other clock (SPH-CHIP-L4-022).
pub const fn clock_enables(peripherals: &[TaskPeripheral]) -> ClockEnables {
    let mut enables = NO_CLOCK;
    let mut rest = peripherals;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one peripheral of `peripherals`.
    while let Some((peripheral, tail)) = rest.split_first() {
        enables.ahb1 |= peripheral.clock.ahb1;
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

/// Gives the reset bits of the peripherals of the tasks: their own bits, and not those of a GPIO
/// port, whose pins the reset of a peripheral must not change (SPH-CHIP-L4-006).
pub const fn reset_bits(peripherals: &[TaskPeripheral]) -> ClockEnables {
    let mut bits = NO_CLOCK;
    let mut rest = peripherals;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one peripheral of `peripherals`.
    while let Some((peripheral, tail)) = rest.split_first() {
        bits.ahb1 |= peripheral.reset.ahb1;
        bits.ahb2 |= peripheral.reset.ahb2;
        bits.apb1 |= peripheral.reset.apb1;
        bits.apb2 |= peripheral.reset.apb2;
        rest = tail;
    }
    bits
}

/// What a restart of its owner does to one peripheral (SPH-CHIP-L4-028, SPH-SUP-011).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestartAction {
    /// Pulse the reset bits, then enable the clock and set the pins again.
    Reset,
    /// Put back the pins that the owner holds on this GPIO port, of the port of this index.
    RestorePins(u8),
    /// Nothing: the peripheral has no reset bit, as the IWDG and the bootloader record region.
    Keep,
}

/// Gives what a restart of its owner does to `peripheral` (SPH-CHIP-L4-028).
pub const fn restart_action(peripheral: &TaskPeripheral) -> RestartAction {
    if let Some(port) = peripheral.gpio {
        return RestartAction::RestorePins(port);
    }
    let bits = peripheral.reset;
    let resets = bits.ahb1 | bits.ahb2 | bits.apb1 | bits.apb2;
    if resets == 0 {
        return RestartAction::Keep;
    }
    RestartAction::Reset
}

/// Gives the RCC_CCIPR bits of the kernel clocks of the peripherals of the tasks, and whether one of
/// them needs the HSI16 (SPH-CHIP-L4-024).
pub const fn kernel_clocks(peripherals: &[TaskPeripheral]) -> KernelClock {
    let mut kernel = NO_KERNEL_CLOCK;
    let mut rest = peripherals;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one peripheral of `peripherals`.
    while let Some((peripheral, tail)) = rest.split_first() {
        kernel.clear |= peripheral.kernel.clear;
        kernel.set |= peripheral.kernel.set;
        kernel.hsi16 = kernel.hsi16 || peripheral.kernel.hsi16;
        rest = tail;
    }
    kernel
}

#[cfg(test)]
mod tests;
