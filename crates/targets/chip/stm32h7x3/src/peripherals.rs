// @relation(SPH-PORT-026, SPH-PORT-027, SPH-PORT-070, SPH-CHIP-H7-020, SPH-CHIP-H7-021, SPH-CHIP-H7-022, SPH-CHIP-H7-010, SPH-CHIP-H7-013, SPH-CHIP-H7-015, SPH-CHIP-H7-016, SPH-CHIP-H7-017, SPH-BLD-016, SPH-BLD-022, SPH-BLD-025, SPH-BLD-026, SPH-BLD-027, SPH-CHIP-H7-014, SPH-CHIP-H7-024, SPH-CHIP-H7-025, SPH-CHIP-H7-026, SPH-CHIP-H7-027, SPH-CHIP-H7-028, SPH-CHIP-H7-029, SPH-PORT-084, SPH-CHIP-H7-032, SPH-CHIP-H7-040, SPH-CHIP-H7-048, SPH-CHIP-H7-050, SPH-CHIP-H7-051, SPH-SHIM-072, SPH-PORT-105, SPH-PORT-107, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The peripherals that a task can own, with the clock and the signals of each (SPH-PORT-026,
//! SPH-CHIP-H7-010). The board declaration states the pins, and the chip layer checks them
//! (SPH-PORT-070, SPH-CHIP-H7-022). The kernel enables the clocks and the pins of the peripherals that
//! the manifest gives to a task, and of no other (SPH-PORT-027).

use crate::pins::{
    AlternateFunction, BoardPin, Candidate, Pin, Signal, Speed, covers_each_signal, port_of,
};
use hs_sophron_shim_core::{Area, same_name};

/// The register blocks of the peripherals that a task may own on the STM32H7x3 (SPH-SHIM-072), from
/// the register boundary addresses of RM0433, table 8: GPIOB to GPIOK, USART2, USART3, UART7, DMA1,
/// DMA2 and DMAMUX1 as one area, SPI1, SPI2, SPI3, I2C2, I2C4, SDMMC1, IWDG1, USB2 OTG_FS, the Ethernet MAC, and FDCAN1,
/// FDCAN2, the CAN CCU and the message RAM as one area. No area holds RCC, PWR, SYSCFG, EXTI, the
/// flash interface, the memory protection of a bus, or another register block of the chip layer. The
/// area of the Ethernet MAC is 8 KiB, the region size of the board: its registers end at 0x40029400,
/// and RM0433 reserves each address from there to 0x4003FFFF.
pub const TASK_PERIPHERAL_AREAS: [Area; 15] = [
    Area {
        base: 0x5802_0400,
        size: 0x2800,
    },
    Area {
        base: 0x4000_4400,
        size: 0x400,
    },
    Area {
        base: 0x4000_4800,
        size: 0x400,
    },
    Area {
        base: 0x4000_7800,
        size: 0x400,
    },
    Area {
        base: 0x4002_0000,
        size: 0xC00,
    },
    Area {
        base: 0x4001_3000,
        size: 0x400,
    },
    Area {
        base: 0x4000_3800,
        size: 0x400,
    },
    Area {
        base: 0x4000_3C00,
        size: 0x400,
    },
    Area {
        base: 0x4000_5800,
        size: 0x400,
    },
    Area {
        base: 0x5800_1C00,
        size: 0x400,
    },
    Area {
        base: 0x5200_7000,
        size: 0x1000,
    },
    Area {
        base: 0x5800_4800,
        size: 0x400,
    },
    Area {
        base: 0x4008_0000,
        size: 0x4_0000,
    },
    Area {
        base: 0x4002_8000,
        size: 0x2000,
    },
    Area {
        base: 0x4000_A000,
        size: 0x3400,
    },
];

/// The register blocks that the chip layer permits a safety task only to own (SPH-PORT-105): none.
pub const SAFETY_TASK_AREAS: [Area; 0] = [];

/// The areas of factory data that the chip layer permits a task to read (SPH-PORT-107): none.
pub const READ_ONLY_AREAS: [Area; 0] = [];

/// The index of each GPIO port, in the order A to K.
const GPIOA: u8 = 0;
const GPIOB: u8 = 1;
const GPIOC: u8 = 2;
const GPIOD: u8 = 3;
const GPIOE: u8 = 4;
const GPIOF: u8 = 5;
const GPIOG: u8 = 6;
const GPIOH: u8 = 7;
const GPIOI: u8 = 8;
const GPIOJ: u8 = 9;
const GPIOK: u8 = 10;

/// False: the memory protection gives a task all the pin registers of a GPIO port, so a task that
/// owns a port can change each pin of it (SPH-BLD-027).
pub const ISOLATES_EACH_PIN: bool = false;

/// The bits of the clock enable registers: RCC_AHB1ENR, RCC_AHB3ENR, RCC_AHB4ENR, RCC_APB1LENR,
/// RCC_APB1HENR and RCC_APB2ENR.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockEnables {
    /// The bits of RCC_AHB4ENR: the GPIO ports.
    pub ahb4: u32,
    /// The bits of RCC_APB1LENR.
    pub apb1l: u32,
    /// The bits of RCC_APB1HENR.
    pub apb1h: u32,
    /// The bits of RCC_APB2ENR.
    pub apb2: u32,
    /// The bits of RCC_AHB1ENR.
    pub ahb1: u32,
    /// The bits of RCC_AHB3ENR.
    pub ahb3: u32,
    /// The bits of RCC_APB4ENR.
    pub apb4: u32,
}

/// No clock.
const NO_CLOCK: ClockEnables = ClockEnables {
    ahb4: 0,
    apb1l: 0,
    apb1h: 0,
    apb2: 0,
    ahb1: 0,
    ahb3: 0,
    apb4: 0,
};

/// A peripheral that a task can own: the clock of its registers, the signals that its pins carry,
/// and the pins that the board declaration states (SPH-PORT-070, SPH-CHIP-H7-022).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskPeripheral {
    /// The clock of the peripheral registers.
    pub clock: ClockEnables,
    /// The bits of the reset registers that reset the peripheral, at the positions of the clock
    /// enable registers (SPH-CHIP-H7-013, SPH-CHIP-H7-026).
    pub reset: ClockEnables,
    /// The signals of the peripheral: for each, the pins that can carry it.
    pub signals: &'static [Signal],
    /// The pins of the board for the peripheral, one for each signal, after [`with_pins`].
    pub pins: &'static [BoardPin],
    /// The output speed of each pin of the peripheral, from its bus clock.
    pub speed: Speed,
    /// True for a USB peripheral, which needs the 48 MHz clock and the USB transceiver supply
    /// before the first task starts (SPH-CHIP-H7-015).
    pub usb: bool,
    /// The VBUS sensing pin of a USB peripheral that the board connects to VBUS. The pin keeps its
    /// reset mode, because the sensing input is an additional function of the pin, and no other
    /// function may use it (SPH-CHIP-H7-015, SPH-BLD-022).
    pub vbus_pin: Option<Pin>,
    /// True for the Ethernet MAC, which needs the RMII selection before its clocks and the I/O
    /// compensation cell before the first task starts (SPH-CHIP-H7-027, SPH-CHIP-H7-029).
    pub ethernet: bool,
    /// True for a card controller, which can take a card detect switch (SPH-BLD-025).
    pub card: bool,
    /// The card detect switch of a card controller: an input with its pull-up enabled, which no
    /// other function may use (SPH-BLD-025).
    pub input_pin: Option<Pin>,
    /// The index of a GPIO port, whose restart puts back the pins that its owner holds instead of a
    /// reset (SPH-SUP-011, SPH-CHIP-H7-014).
    pub gpio: Option<u8>,
}

/// One candidate pin of a signal.
const fn on(port: u8, number: u32, function: AlternateFunction) -> Candidate {
    Candidate {
        pin: Pin { port, number },
        function,
    }
}

// The pins that can carry each signal, from DS12117, table 9. A board chooses one pin for each
// signal (SPH-CHIP-H7-022).
const AF4: AlternateFunction = AlternateFunction::AF4;
const AF5: AlternateFunction = AlternateFunction::AF5;
const AF6: AlternateFunction = AlternateFunction::AF6;
const AF7: AlternateFunction = AlternateFunction::AF7;
const AF10: AlternateFunction = AlternateFunction::AF10;
const AF11: AlternateFunction = AlternateFunction::AF11;
const AF12: AlternateFunction = AlternateFunction::AF12;
const USART2_TX: [Candidate; 2] = [on(GPIOA, 2, AF7), on(GPIOD, 5, AF7)];
const USART2_RX: [Candidate; 2] = [on(GPIOA, 3, AF7), on(GPIOD, 6, AF7)];
const USART3_TX: [Candidate; 3] = [on(GPIOB, 10, AF7), on(GPIOC, 10, AF7), on(GPIOD, 8, AF7)];
const USART3_RX: [Candidate; 3] = [on(GPIOB, 11, AF7), on(GPIOC, 11, AF7), on(GPIOD, 9, AF7)];
const UART7_TX: [Candidate; 4] = [
    on(GPIOA, 15, AF11),
    on(GPIOB, 4, AF11),
    on(GPIOE, 8, AF7),
    on(GPIOF, 7, AF7),
];
const UART7_RX: [Candidate; 4] = [
    on(GPIOA, 8, AF11),
    on(GPIOB, 3, AF11),
    on(GPIOE, 7, AF7),
    on(GPIOF, 6, AF7),
];
const SPI1_SCK: [Candidate; 3] = [on(GPIOA, 5, AF5), on(GPIOB, 3, AF5), on(GPIOG, 11, AF5)];
const SPI1_MISO: [Candidate; 3] = [on(GPIOA, 6, AF5), on(GPIOB, 4, AF5), on(GPIOG, 9, AF5)];
const SPI1_MOSI: [Candidate; 3] = [on(GPIOA, 7, AF5), on(GPIOB, 5, AF5), on(GPIOD, 7, AF5)];
const SPI2_SCK: [Candidate; 4] = [
    on(GPIOB, 10, AF5),
    on(GPIOB, 13, AF5),
    on(GPIOD, 3, AF5),
    on(GPIOI, 1, AF5),
];
const SPI2_MISO: [Candidate; 3] = [on(GPIOB, 14, AF5), on(GPIOC, 2, AF5), on(GPIOI, 2, AF5)];
const SPI2_MOSI: [Candidate; 4] = [
    on(GPIOB, 15, AF5),
    on(GPIOC, 1, AF5),
    on(GPIOC, 3, AF5),
    on(GPIOI, 3, AF5),
];
const SPI3_SCK: [Candidate; 2] = [on(GPIOB, 3, AF6), on(GPIOC, 10, AF6)];
const SPI3_MISO: [Candidate; 2] = [on(GPIOB, 4, AF6), on(GPIOC, 11, AF6)];
const SPI3_MOSI: [Candidate; 4] = [
    on(GPIOD, 6, AF5),
    on(GPIOC, 12, AF6),
    on(GPIOB, 2, AF7),
    on(GPIOB, 5, AF7),
];
const I2C2_SCL: [Candidate; 3] = [on(GPIOB, 10, AF4), on(GPIOF, 1, AF4), on(GPIOH, 4, AF4)];
const I2C2_SDA: [Candidate; 3] = [on(GPIOB, 11, AF4), on(GPIOF, 0, AF4), on(GPIOH, 5, AF4)];
const I2C4_SCL: [Candidate; 5] = [
    on(GPIOD, 12, AF4),
    on(GPIOF, 14, AF4),
    on(GPIOH, 11, AF4),
    on(GPIOB, 6, AF6),
    on(GPIOB, 8, AF6),
];
const I2C4_SDA: [Candidate; 5] = [
    on(GPIOD, 13, AF4),
    on(GPIOF, 15, AF4),
    on(GPIOH, 12, AF4),
    on(GPIOB, 7, AF6),
    on(GPIOB, 9, AF6),
];
const USB2_DM: [Candidate; 1] = [on(GPIOA, 11, AF10)];
const USB2_DP: [Candidate; 1] = [on(GPIOA, 12, AF10)];
// The RMII signals of the Ethernet MAC on AF11 (SPH-CHIP-H7-025). The LQFP144 package has no
// port I, so the RMII pins of ports H and I of larger packages are not candidates.
const ETH_REF_CLK: [Candidate; 1] = [on(GPIOA, 1, AF11)];
const ETH_MDIO: [Candidate; 1] = [on(GPIOA, 2, AF11)];
const ETH_MDC: [Candidate; 1] = [on(GPIOC, 1, AF11)];
const ETH_CRS_DV: [Candidate; 1] = [on(GPIOA, 7, AF11)];
const ETH_RXD0: [Candidate; 1] = [on(GPIOC, 4, AF11)];
const ETH_RXD1: [Candidate; 1] = [on(GPIOC, 5, AF11)];
const ETH_TX_EN: [Candidate; 2] = [on(GPIOB, 11, AF11), on(GPIOG, 11, AF11)];
const ETH_TXD0: [Candidate; 2] = [on(GPIOB, 12, AF11), on(GPIOG, 13, AF11)];
const ETH_TXD1: [Candidate; 3] = [
    on(GPIOB, 13, AF11),
    on(GPIOG, 12, AF11),
    on(GPIOG, 14, AF11),
];
const SDMMC1_CK: [Candidate; 1] = [on(GPIOC, 12, AF12)];
const SDMMC1_CMD: [Candidate; 1] = [on(GPIOD, 2, AF12)];
const SDMMC1_D0: [Candidate; 1] = [on(GPIOC, 8, AF12)];
const SDMMC1_D1: [Candidate; 1] = [on(GPIOC, 9, AF12)];
const SDMMC1_D2: [Candidate; 1] = [on(GPIOC, 10, AF12)];
const SDMMC1_D3: [Candidate; 1] = [on(GPIOC, 11, AF12)];

/// The VBUS sensing pin of the USB2 full-speed transceiver: PA9.
const USB2_VBUS_PIN: Pin = Pin {
    port: GPIOA,
    number: 9,
};

/// A peripheral with the clock `clock`, the signals `signals`, and no pin yet.
const fn serial(clock: ClockEnables, signals: &'static [Signal]) -> TaskPeripheral {
    TaskPeripheral {
        clock,
        reset: clock,
        signals,
        pins: &[],
        speed: Speed::Medium,
        usb: false,
        vbus_pin: None,
        ethernet: false,
        card: false,
        input_pin: None,
        gpio: None,
    }
}

/// A clock enable bit of RCC_APB1LENR.
const fn apb1l(bit: u32) -> ClockEnables {
    ClockEnables {
        ahb4: 0,
        apb1l: bit,
        apb1h: 0,
        apb2: 0,
        ahb1: 0,
        ahb3: 0,
        apb4: 0,
    }
}

/// A GPIO port that a task owns: its clock, and no pin of a peripheral.
const fn gpio_port(index: u8) -> TaskPeripheral {
    let mut port = serial(
        ClockEnables {
            ahb4: port_clock(Pin {
                port: index,
                number: 0,
            }),
            apb1l: 0,
            apb1h: 0,
            apb2: 0,
            ahb1: 0,
            ahb3: 0,
            apb4: 0,
        },
        &[],
    );
    port.gpio = Some(index);
    port
}

/// Each peripheral that the chip layer supports for a task, by the name of the board declaration.
/// GPIOA holds the SWD pins, so no task owns it (SPH-CHIP-H7-021).
pub const TASK_PERIPHERALS: [(&str, TaskPeripheral); 24] = [
    ("gpiob", gpio_port(GPIOB)),
    ("gpioc", gpio_port(GPIOC)),
    ("gpiod", gpio_port(GPIOD)),
    ("gpioe", gpio_port(GPIOE)),
    ("gpiof", gpio_port(GPIOF)),
    ("gpiog", gpio_port(GPIOG)),
    ("gpioh", gpio_port(GPIOH)),
    ("gpioi", gpio_port(GPIOI)),
    ("gpioj", gpio_port(GPIOJ)),
    ("gpiok", gpio_port(GPIOK)),
    ("usart2", serial(apb1l(1 << 17), &[&USART2_TX, &USART2_RX])),
    // USART3EN and USART3RST, bit 18 (SPH-CHIP-H7-020).
    ("usart3", serial(apb1l(1 << 18), &[&USART3_TX, &USART3_RX])),
    // UART7EN and UART7RST, bit 30 (SPH-CHIP-H7-048).
    ("uart7", serial(apb1l(1 << 30), &[&UART7_TX, &UART7_RX])),
    (
        "dma1",
        // DMA1EN and DMA2EN also clock DMAMUX1 (RM0433 section 8.7.29). The two engines and the
        // multiplexer are one task peripheral: one DMA task owns them (SPH-PORT-044).
        serial(
            ClockEnables {
                ahb4: 0,
                apb1l: 0,
                apb1h: 0,
                apb2: 0,
                ahb1: 0b11,
                ahb3: 0,
                apb4: 0,
            },
            &[],
        ),
    ),
    (
        "spi1",
        serial(
            ClockEnables {
                ahb4: 0,
                apb1l: 0,
                apb1h: 0,
                apb2: 1 << 12,
                ahb1: 0,
                ahb3: 0,
                apb4: 0,
            },
            &[&SPI1_SCK, &SPI1_MISO, &SPI1_MOSI],
        ),
    ),
    (
        "spi2",
        serial(apb1l(1 << 14), &[&SPI2_SCK, &SPI2_MISO, &SPI2_MOSI]),
    ),
    // SPI3EN and SPI3RST, bit 15 (SPH-CHIP-H7-050).
    (
        "spi3",
        serial(apb1l(1 << 15), &[&SPI3_SCK, &SPI3_MISO, &SPI3_MOSI]),
    ),
    ("i2c2", serial(apb1l(1 << 22), &[&I2C2_SCL, &I2C2_SDA])),
    // I2C4EN and I2C4RST, bit 7 of the APB4 registers: I2C4 is in domain D3 (SPH-CHIP-H7-051).
    (
        "i2c4",
        serial(
            ClockEnables {
                apb4: 1 << 7,
                ..NO_CLOCK
            },
            &[&I2C4_SCL, &I2C4_SDA],
        ),
    ),
    ("sdmmc1", SDMMC1),
    // IWDG1 runs from LSI, which it starts itself, and has no clock enable bit and no reset bit
    // (SPH-CHIP-H7-016). A restart of its owner resets nothing for it.
    ("iwdg1", serial(NO_CLOCK, &[])),
    ("usb2", USB2),
    ("eth", ETH),
    // FDCAN1, FDCAN2, the clock calibration unit and the message RAM: one clock bit and one reset
    // bit, and a message RAM that both controllers write. One task owns them (SPH-CHIP-H7-040).
    ("fdcan", FDCAN),
];

/// The FDCAN block: FDCANEN in RCC_APB1HENR and FDCANRST in RCC_APB1HRSTR, bit 8 of each (RM0433
/// sections 8.7.46 and 8.7.34). It has no pin: a board that connects a transceiver adds the pins
/// with the chip layer (SPH-CHIP-H7-040).
const FDCAN: TaskPeripheral = serial(
    ClockEnables {
        ahb4: 0,
        apb1l: 0,
        apb1h: 1 << 8,
        apb2: 0,
        ahb1: 0,
        ahb3: 0,
        apb4: 0,
    },
    &[],
);

/// SDMMC1: SDMMC1EN in RCC_AHB3ENR, and SDMMC1RST in RCC_AHB3RSTR at the same position (RM0433
/// sections 8.7.28 and 8.7.40). A bus of 24 MHz needs a very high output speed (SPH-CHIP-H7-017).
const SDMMC1: TaskPeripheral = TaskPeripheral {
    clock: ClockEnables {
        ahb4: 0,
        apb1l: 0,
        apb1h: 0,
        apb2: 0,
        ahb1: 0,
        ahb3: 1 << 16,
        apb4: 0,
    },
    reset: ClockEnables {
        ahb4: 0,
        apb1l: 0,
        apb1h: 0,
        apb2: 0,
        ahb1: 0,
        ahb3: 1 << 16,
        apb4: 0,
    },
    signals: &[
        &SDMMC1_CK,
        &SDMMC1_CMD,
        &SDMMC1_D0,
        &SDMMC1_D1,
        &SDMMC1_D2,
        &SDMMC1_D3,
    ],
    pins: &[],
    speed: Speed::VeryHigh,
    usb: false,
    vbus_pin: None,
    ethernet: false,
    card: true,
    input_pin: None,
    gpio: None,
};

/// USB2: USB2OTGHSEN. The ULPI clock, bit 28, stays off: this instance has its own full-speed
/// transceiver (RM0433 section 8.7.40), which gives the line levels itself.
const USB2: TaskPeripheral = TaskPeripheral {
    clock: ClockEnables {
        ahb4: 0,
        apb1l: 0,
        apb1h: 0,
        apb2: 0,
        ahb1: 1 << 27,
        ahb3: 0,
        apb4: 0,
    },
    reset: ClockEnables {
        ahb4: 0,
        apb1l: 0,
        apb1h: 0,
        apb2: 0,
        ahb1: 1 << 27,
        ahb3: 0,
        apb4: 0,
    },
    signals: &[&USB2_DM, &USB2_DP],
    pins: &[],
    speed: Speed::Medium,
    usb: true,
    vbus_pin: None,
    ethernet: false,
    card: false,
    input_pin: None,
    gpio: None,
};

/// The Ethernet MAC: ETH1MACEN, ETH1TXEN and ETH1RXEN in RCC_AHB1ENR (RM0433 section 8.7.41), and
/// ETH1MACRST alone in RCC_AHB1RSTR, where bits 16 and 17 are reserved (RM0433 section 8.7.29). The
/// pins run at high speed, at which DS12117 states the RMII timing (SPH-CHIP-H7-024 to
/// SPH-CHIP-H7-028).
const ETH: TaskPeripheral = TaskPeripheral {
    clock: ClockEnables {
        ahb4: 0,
        apb1l: 0,
        apb1h: 0,
        apb2: 0,
        ahb1: 0b111 << 15,
        ahb3: 0,
        apb4: 0,
    },
    reset: ClockEnables {
        ahb4: 0,
        apb1l: 0,
        apb1h: 0,
        apb2: 0,
        ahb1: 1 << 15,
        ahb3: 0,
        apb4: 0,
    },
    signals: &[
        &ETH_REF_CLK,
        &ETH_MDIO,
        &ETH_MDC,
        &ETH_CRS_DV,
        &ETH_RXD0,
        &ETH_RXD1,
        &ETH_TX_EN,
        &ETH_TXD0,
        &ETH_TXD1,
    ],
    pins: &[],
    speed: Speed::High,
    usb: false,
    vbus_pin: None,
    ethernet: true,
    card: false,
    input_pin: None,
    gpio: None,
};

/// SYSCFG_PMCR.EPIS, bits 21 to 23: the interface of the Ethernet MAC.
pub const PMCR_EPIS: u32 = 0b111 << 21;
/// The value of SYSCFG_PMCR.EPIS for RMII (RM0433 section 12.3.1).
pub const PMCR_EPIS_RMII: u32 = 0b100 << 21;

/// Gives the value of SYSCFG_PMCR from its value `pmcr` with the RMII interface selected for the
/// Ethernet MAC. The other bits keep their values (SPH-CHIP-H7-027).
pub const fn rmii_selection(pmcr: u32) -> u32 {
    (pmcr & !PMCR_EPIS) | PMCR_EPIS_RMII
}

/// Tells whether a task owns the Ethernet MAC, so that the chip layer selects RMII and enables the
/// I/O compensation cell (SPH-CHIP-H7-027, SPH-CHIP-H7-029).
pub const fn needs_ethernet(peripherals: &[TaskPeripheral]) -> bool {
    let mut rest = peripherals;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one peripheral of `peripherals`.
    while let Some((peripheral, tail)) = rest.split_first() {
        if peripheral.ethernet {
            return true;
        }
        rest = tail;
    }
    false
}

/// Gives `peripheral` with the pins that the board declaration states for it, or `None` when the
/// pins do not give each signal of the peripheral exactly one pin with its alternate function
/// (SPH-CHIP-H7-022, SPH-BLD-037). The build evaluates it in a constant for each peripheral of the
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

/// PWR_CR3.USB33DEN: the supply detector of the USB transceiver.
pub const CR3_USB33DEN: u32 = 1 << 24;
/// PWR_CR3.USBREGEN: the internal USB regulator, which makes VDD33USB from VDD50USB.
pub const CR3_USBREGEN: u32 = 1 << 25;

/// Gives the value of PWR_CR3 from its value `cr3` for the USB transceiver: the board supplies
/// VDD33USB directly, so the internal regulator is off and the detector is on (SPH-CHIP-H7-015). The other bits keep their values; the supply bits of the core are write-once.
pub const fn usb_supply(cr3: u32) -> u32 {
    (cr3 & !CR3_USBREGEN) | CR3_USB33DEN
}

/// RCC_AHB1LPENR.USB2OTGHSULPILPEN: the clock of the ULPI interface of USB2 in sleep mode.
pub const AHB1LP_USB2_ULPI: u32 = 1 << 28;

/// Gives the value of RCC_AHB1LPENR from its value `lpenr` for the USB2 core: the ULPI clock is off
/// in sleep mode, because the core uses its own full-speed transceiver and the
/// processor sleeps in the idle loop (SPH-CHIP-H7-015). The other bits keep their values.
pub const fn usb_sleep_clocks(lpenr: u32) -> u32 {
    lpenr & !AHB1LP_USB2_ULPI
}

/// Tells whether a task owns a USB peripheral, so that the chip layer starts the 48 MHz clock and
/// the USB transceiver supply (SPH-CHIP-H7-015).
pub const fn needs_usb(peripherals: &[TaskPeripheral]) -> bool {
    let mut rest = peripherals;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one peripheral of `peripherals`.
    while let Some((peripheral, tail)) = rest.split_first() {
        if peripheral.usb {
            return true;
        }
        rest = tail;
    }
    false
}

/// Gives `peripheral` with the VBUS sensing of the board declaration: `None` for a peripheral that
/// does not state it, else whether the board connects VBUS. A USB peripheral that the board
/// connects to VBUS gets its sensing pin. Gives `None` for a USB peripheral that does not state
/// the sensing, and for another peripheral that states it (SPH-BLD-022). The build evaluates it in
/// a constant for each peripheral of the manifest.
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
    if detect {
        sensed.vbus_pin = Some(USB2_VBUS_PIN);
    }
    Some(sensed)
}

/// Gives `peripheral` with the card detect switch of the board declaration: the port and the pin,
/// or `None` for no switch. Gives `None` for a switch on a peripheral that is not a card controller,
/// and for a port that is not a GPIO port (SPH-BLD-025). The build evaluates it in a constant for
/// each peripheral of the manifest.
pub const fn with_card_detect(
    peripheral: TaskPeripheral,
    detect: Option<(&str, u32)>,
) -> Option<TaskPeripheral> {
    let Some((port, number)) = detect else {
        return Some(peripheral);
    };
    let Some(index) = port_of(port) else {
        return None;
    };
    if !peripheral.card || number > 15 {
        return None;
    }
    let mut detected = peripheral;
    detected.input_pin = Some(Pin {
        port: index,
        number,
    });
    Some(detected)
}

/// Gives `peripheral` with the link of the board declaration (SPH-PORT-084, SPH-CHIP-H7-032). The
/// Ethernet MAC needs a link of 100 Mbit/s, with either duplex: at 10 Mbit/s on RMII the MAC drops
/// frames (ES0392, erratum 2.26.20). Another peripheral takes no link.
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
    if !peripheral.ethernet || speed_mbps != 100 {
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

/// Gives the number of pins of GPIO port `port`: 16 for each port GPIOA to GPIOK, and 0 for a name
/// that is not such a port. The kernel build checks each pin that the manifest names against it
/// (SPH-BLD-033).
pub const fn pin_count(port: &str) -> u32 {
    if port_of(port).is_some() {
        return 16;
    }
    0
}

/// Tells whether pin `pin` of GPIO port `port` is a pin of one of `peripherals`, its VBUS sensing
/// pin included. The kernel build
/// evaluates it in a constant for each chip select of the system (SPH-BLD-016).
pub const fn is_peripheral_pin(peripherals: &[TaskPeripheral], port: &str, pin: u32) -> bool {
    let Some(base) = port_of(port) else {
        return false;
    };
    let mut rest = peripherals;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one peripheral of `peripherals`.
    while let Some((peripheral, tail)) = rest.split_first() {
        if let Some(sensing) = peripheral.vbus_pin {
            if sensing.port == base && sensing.number == pin {
                return true;
            }
        }
        if let Some(input) = peripheral.input_pin {
            if input.port == base && input.number == pin {
                return true;
            }
        }
        let mut pins = peripheral.pins;
        // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one pin of the peripheral.
        while let Some((alternate, others)) = pins.split_first() {
            let same = alternate.pin.port == base && alternate.pin.number == pin;
            if same {
                return true;
            }
            pins = others;
        }
        rest = tail;
    }
    false
}

/// Gives the bits of the pins of port `port` that the peripherals of `peripherals` use, for each
/// peripheral whose entry in `counted` is true: their pins, their VBUS sensing pins and their card
/// detect pins. The kernel build evaluates it in a constant for each GPIO port of a task
/// (SPH-BLD-026, SPH-BLD-027).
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
    if let Some(sensing) = peripheral.vbus_pin {
        bits |= pin_bit(sensing, base);
    }
    if let Some(input) = peripheral.input_pin {
        bits |= pin_bit(input, base);
    }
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

/// The clock bit of the GPIO port of a pin in RCC_AHB4ENR, at the position of the port index.
pub(crate) const fn port_clock(pin: Pin) -> u32 {
    let Some(bit) = 1_u32.checked_shl(crate::pins::wide(pin.port)) else {
        return 0;
    };
    bit
}

/// The bits of the reset registers of the clock controller for a peripheral: RCC_AHB1RSTR,
/// RCC_AHB3RSTR, RCC_AHB4RSTR, RCC_APB1LRSTR, RCC_APB1HRSTR, RCC_APB2RSTR and RCC_APB4RSTR. A reset bit is at the position of the
/// clock enable bit of the peripheral (RM0433 section 8.7). The reset of a peripheral is its own,
/// and not that of the GPIO ports of its pins (SPH-CHIP-H7-013). The Ethernet MAC has three clock
/// bits and one reset bit (SPH-CHIP-H7-026).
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
        enables.ahb4 |= peripheral.clock.ahb4;
        enables.apb1l |= peripheral.clock.apb1l;
        enables.apb1h |= peripheral.clock.apb1h;
        enables.apb2 |= peripheral.clock.apb2;
        enables.ahb1 |= peripheral.clock.ahb1;
        enables.ahb3 |= peripheral.clock.ahb3;
        enables.apb4 |= peripheral.clock.apb4;
        if let Some(input) = peripheral.input_pin {
            enables.ahb4 |= port_clock(input);
        }
        let mut pins = peripheral.pins;
        // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one pin of the peripheral.
        while let Some((alternate, others)) = pins.split_first() {
            enables.ahb4 |= port_clock(alternate.pin);
            pins = others;
        }
        rest = tail;
    }
    enables
}

#[cfg(test)]
mod tests;
