// @relation(SPH-PORT-026, SPH-PORT-027, SPH-PORT-070, SPH-CHIP-H7-010, SPH-CHIP-H7-013, SPH-CHIP-H7-020, SPH-CHIP-H7-021, SPH-CHIP-H7-022, SPH-BLD-016, SPH-BLD-037, SPH-PORT-044, SPH-CHIP-H7-015, SPH-BLD-022, SPH-CHIP-H7-016, SPH-CHIP-H7-017, SPH-BLD-025, SPH-BLD-026, SPH-BLD-027, SPH-CHIP-H7-024, SPH-CHIP-H7-025, SPH-CHIP-H7-026, SPH-CHIP-H7-027, SPH-CHIP-H7-028, SPH-CHIP-H7-029, SPH-PORT-084, SPH-CHIP-H7-032, SPH-CHIP-H7-040, SPH-CHIP-H7-048, SPH-CHIP-H7-050, SPH-CHIP-H7-051, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "test code panics to report a failure"
)]
use super::*;
use crate::pins::{OutputType, board_pin};

const AHB4_GPIOB: u32 = 1 << 1;
const AHB4_GPIOC: u32 = 1 << 2;
const AHB4_GPIOD: u32 = 1 << 3;
const APB1L_USART2: u32 = 1 << 17;
const APB1L_USART3: u32 = 1 << 18;
const APB1L_UART7: u32 = 1 << 30;
const AHB4_GPIOE: u32 = 1 << 4;
const APB1L_SPI2: u32 = 1 << 14;
const APB1L_SPI3: u32 = 1 << 15;
const APB4_I2C4: u32 = 1 << 7;
const APB1L_I2C2: u32 = 1 << 22;
const AHB4_GPIOF: u32 = 1 << 5;
const AHB4_GPIOI: u32 = 1 << 8;

/// A pin of a board declaration.
fn at(port: &str, number: u32, function: u32, output: &str) -> BoardPin {
    board_pin(port, number, function, output).expect("a pin of the chip")
}

/// Gives a peripheral of the chip layer with the pins of a board.
fn placed(name: &str, pins: Vec<BoardPin>) -> TaskPeripheral {
    let peripheral = task_peripheral(name).expect("supported");
    with_pins(peripheral, Vec::leak(pins)).expect("the pins carry the signals")
}

fn usart2() -> TaskPeripheral {
    placed(
        "usart2",
        vec![
            at("gpiod", 5, 7, "push-pull"),
            at("gpiod", 6, 7, "push-pull"),
        ],
    )
}

fn spi2() -> TaskPeripheral {
    placed(
        "spi2",
        vec![
            at("gpioi", 1, 5, "push-pull"),
            at("gpioi", 2, 5, "push-pull"),
            at("gpioi", 3, 5, "push-pull"),
        ],
    )
}

fn sdmmc1() -> TaskPeripheral {
    let mut pins = vec![
        at("gpioc", 12, 12, "push-pull"),
        at("gpiod", 2, 12, "push-pull"),
    ];
    for number in 8..12 {
        pins.push(at("gpioc", number, 12, "push-pull"));
    }
    placed("sdmmc1", pins)
}

fn usb2() -> TaskPeripheral {
    placed(
        "usb2",
        vec![
            at("gpioa", 11, 10, "push-pull"),
            at("gpioa", 12, 10, "push-pull"),
        ],
    )
}

/// @relation(SPH-PORT-026, scope=function, role=Verifies)
#[test]
fn each_supported_peripheral_is_found_by_its_name() {
    for (name, peripheral) in TASK_PERIPHERALS {
        assert_eq!(task_peripheral(name), Some(peripheral), "{name}");
        assert!(
            peripheral.pins.is_empty(),
            "the chip layer holds no pin of {name}"
        );
    }
}

/// @relation(SPH-PORT-026, SPH-CHIP-H7-021, scope=function, role=Verifies)
#[test]
fn a_peripheral_without_support_is_not_found() {
    for name in ["usart4", "usart", "usart22", "", "USART2", "gpioa", "gpiol"] {
        assert_eq!(task_peripheral(name), None, "{name:?}");
    }
}

/// @relation(SPH-CHIP-H7-021, scope=function, role=Verifies)
#[test]
fn each_port_from_gpiob_to_gpiok_is_a_peripheral_that_a_task_can_own() {
    for (index, letter) in (1_u8..).zip('b'..='k') {
        let name = format!("gpio{letter}");
        let port = task_peripheral(&name).expect("supported");
        assert_eq!(port.gpio, Some(index), "{name}");
        assert_eq!(clock_enables(&[port]).ahb4, 1 << index, "{name}");
    }
    assert_eq!(GPIOK, 10, "GPIOK is the last port");
}

/// @relation(SPH-PORT-070, SPH-CHIP-H7-022, SPH-BLD-037, scope=function, role=Verifies)
#[test]
fn a_board_pin_takes_its_port_number_function_and_output() {
    let pin = at("gpiod", 8, 7, "push-pull");
    assert_eq!(
        pin.pin,
        Pin {
            port: GPIOD,
            number: 8
        }
    );
    assert_eq!(pin.function, AlternateFunction::AF7);
    assert_eq!(pin.output, OutputType::PushPull);
    assert_eq!(
        at("gpiof", 0, 4, "open-drain").output,
        OutputType::OpenDrain
    );
    assert_eq!(board_pin("gpioz", 8, 7, "push-pull"), None, "no such port");
    assert_eq!(board_pin("gpiod", 16, 7, "push-pull"), None, "no such pin");
    assert_eq!(
        board_pin("gpiod", 8, 16, "push-pull"),
        None,
        "no such function"
    );
    assert_eq!(board_pin("gpiod", 8, 7, "open"), None, "no such output");
}

/// @relation(SPH-CHIP-H7-020, SPH-CHIP-H7-022, scope=function, role=Verifies)
#[test]
fn usart3_takes_the_console_pins_of_a_board() {
    let usart3 = placed(
        "usart3",
        vec![
            at("gpiod", 8, 7, "push-pull"),
            at("gpiod", 9, 7, "push-pull"),
        ],
    );
    assert_eq!(
        clock_enables(&[usart3]),
        ClockEnables {
            ahb4: AHB4_GPIOD,
            apb1l: APB1L_USART3,
            apb1h: 0,
            apb2: 0,
            ahb1: 0,
            ahb3: 0,
            apb4: 0
        }
    );
    assert_eq!(reset_bits(&usart3).apb1l, APB1L_USART3, "USART3RST");
    for (tx, rx) in [
        (("gpiob", 10), ("gpiob", 11)),
        (("gpioc", 10), ("gpioc", 11)),
    ] {
        let pins = vec![
            at(tx.0, tx.1, 7, "push-pull"),
            at(rx.0, rx.1, 7, "push-pull"),
        ];
        let peripheral = task_peripheral("usart3").expect("usart3");
        assert!(with_pins(peripheral, Vec::leak(pins)).is_some(), "{tx:?}");
    }
}

/// @relation(SPH-CHIP-H7-048, SPH-CHIP-H7-022, scope=function, role=Verifies)
#[test]
fn uart7_takes_the_pins_of_each_function_column() {
    let uart7 = placed(
        "uart7",
        vec![
            at("gpioe", 8, 7, "push-pull"),
            at("gpiof", 6, 7, "push-pull"),
        ],
    );
    assert_eq!(
        clock_enables(&[uart7]),
        ClockEnables {
            ahb4: AHB4_GPIOE | AHB4_GPIOF,
            apb1l: APB1L_UART7,
            apb1h: 0,
            apb2: 0,
            ahb1: 0,
            ahb3: 0,
            apb4: 0
        }
    );
    assert_eq!(reset_bits(&uart7).apb1l, APB1L_UART7, "UART7RST");
    for (tx, rx, function) in [
        (("gpiof", 7), ("gpioe", 7), 7),
        (("gpioa", 15), ("gpioa", 8), 11),
        (("gpiob", 4), ("gpiob", 3), 11),
    ] {
        let pins = vec![
            at(tx.0, tx.1, function, "push-pull"),
            at(rx.0, rx.1, function, "push-pull"),
        ];
        let peripheral = task_peripheral("uart7").expect("uart7");
        assert!(with_pins(peripheral, Vec::leak(pins)).is_some(), "{tx:?}");
    }
    // PE8 carries UART7_TX on AF7 only, and PA15 on AF11 only (DS12117, table 9).
    for (tx, rx) in [
        (
            at("gpioe", 8, 11, "push-pull"),
            at("gpiof", 6, 7, "push-pull"),
        ),
        (
            at("gpioa", 15, 7, "push-pull"),
            at("gpioa", 8, 11, "push-pull"),
        ),
    ] {
        let peripheral = task_peripheral("uart7").expect("uart7");
        assert_eq!(with_pins(peripheral, Vec::leak(vec![tx, rx])), None);
    }
}

/// @relation(SPH-CHIP-H7-048, SPH-SHIM-072, scope=function, role=Verifies)
#[test]
fn a_task_may_own_the_registers_of_uart7() {
    let uart7 = Area {
        base: 0x4000_7800,
        size: 0x400,
    };
    assert!(
        TASK_PERIPHERAL_AREAS.contains(&uart7),
        "the register block of UART7 is a task peripheral area"
    );
}

/// @relation(SPH-CHIP-H7-050, SPH-CHIP-H7-022, scope=function, role=Verifies)
#[test]
fn spi3_takes_the_pins_of_each_function_column() {
    let spi3 = placed(
        "spi3",
        vec![
            at("gpioc", 10, 6, "push-pull"),
            at("gpioc", 11, 6, "push-pull"),
            at("gpiob", 2, 7, "push-pull"),
        ],
    );
    assert_eq!(
        clock_enables(&[spi3]),
        ClockEnables {
            ahb4: AHB4_GPIOB | AHB4_GPIOC,
            apb1l: APB1L_SPI3,
            apb1h: 0,
            apb2: 0,
            ahb1: 0,
            ahb3: 0,
            apb4: 0
        }
    );
    assert_eq!(reset_bits(&spi3).apb1l, APB1L_SPI3, "SPI3RST");
    for (sck, miso, mosi) in [
        (("gpiob", 3, 6), ("gpiob", 4, 6), ("gpiod", 6, 5)),
        (("gpioc", 10, 6), ("gpioc", 11, 6), ("gpioc", 12, 6)),
        (("gpiob", 3, 6), ("gpiob", 4, 6), ("gpiob", 5, 7)),
    ] {
        let pins = vec![
            at(sck.0, sck.1, sck.2, "push-pull"),
            at(miso.0, miso.1, miso.2, "push-pull"),
            at(mosi.0, mosi.1, mosi.2, "push-pull"),
        ];
        let peripheral = task_peripheral("spi3").expect("spi3");
        assert!(with_pins(peripheral, Vec::leak(pins)).is_some(), "{mosi:?}");
    }
    // PB2 carries SPI3_MOSI on AF7 only, and PC10 SPI3_SCK on AF6 only (DS12117, table 9).
    for (sck, mosi) in [
        (
            at("gpioc", 10, 6, "push-pull"),
            at("gpiob", 2, 6, "push-pull"),
        ),
        (
            at("gpioc", 10, 5, "push-pull"),
            at("gpiob", 2, 7, "push-pull"),
        ),
    ] {
        let pins = vec![sck, at("gpioc", 11, 6, "push-pull"), mosi];
        let peripheral = task_peripheral("spi3").expect("spi3");
        assert_eq!(with_pins(peripheral, Vec::leak(pins)), None);
    }
}

/// @relation(SPH-CHIP-H7-051, SPH-CHIP-H7-022, scope=function, role=Verifies)
#[test]
fn i2c4_takes_the_pins_of_each_function_column() {
    let i2c4 = placed(
        "i2c4",
        vec![
            at("gpiof", 14, 4, "open-drain"),
            at("gpiof", 15, 4, "open-drain"),
        ],
    );
    assert_eq!(
        clock_enables(&[i2c4]),
        ClockEnables {
            ahb4: AHB4_GPIOF,
            apb4: APB4_I2C4,
            ..NO_CLOCK
        }
    );
    assert_eq!(reset_bits(&i2c4).apb4, APB4_I2C4, "I2C4RST");
    for (scl, sda, function) in [
        (("gpiod", 12), ("gpiod", 13), 4),
        (("gpioh", 11), ("gpioh", 12), 4),
        (("gpiob", 6), ("gpiob", 7), 6),
        (("gpiob", 8), ("gpiob", 9), 6),
    ] {
        let pins = vec![
            at(scl.0, scl.1, function, "open-drain"),
            at(sda.0, sda.1, function, "open-drain"),
        ];
        let peripheral = task_peripheral("i2c4").expect("i2c4");
        assert!(with_pins(peripheral, Vec::leak(pins)).is_some(), "{scl:?}");
    }
    // PF14 carries I2C4_SCL on AF4 only, and PB6 on AF6 only (DS12117, table 9).
    for (scl, sda) in [
        (
            at("gpiof", 14, 6, "open-drain"),
            at("gpiof", 15, 4, "open-drain"),
        ),
        (
            at("gpiob", 6, 4, "open-drain"),
            at("gpiob", 7, 6, "open-drain"),
        ),
    ] {
        let peripheral = task_peripheral("i2c4").expect("i2c4");
        assert_eq!(with_pins(peripheral, Vec::leak(vec![scl, sda])), None);
    }
}

/// @relation(SPH-CHIP-H7-051, SPH-SHIM-072, scope=function, role=Verifies)
#[test]
fn a_task_may_own_the_registers_of_i2c4() {
    let i2c4 = Area {
        base: 0x5800_1C00,
        size: 0x400,
    };
    assert!(
        TASK_PERIPHERAL_AREAS.contains(&i2c4),
        "the register block of I2C4 is a task peripheral area"
    );
}

/// @relation(SPH-CHIP-H7-050, SPH-SHIM-072, scope=function, role=Verifies)
#[test]
fn a_task_may_own_the_registers_of_spi3() {
    let spi3 = Area {
        base: 0x4000_3C00,
        size: 0x400,
    };
    assert!(
        TASK_PERIPHERAL_AREAS.contains(&spi3),
        "the register block of SPI3 is a task peripheral area"
    );
}

/// @relation(SPH-CHIP-H7-022, SPH-BLD-037, scope=function, role=Verifies)
#[test]
fn pins_that_do_not_carry_each_signal_once_are_refused() {
    let usart3 = task_peripheral("usart3").expect("usart3");
    let refused: [&[BoardPin]; 5] = [
        Vec::leak(vec![at("gpiod", 8, 7, "push-pull")]),
        Vec::leak(vec![
            at("gpiod", 8, 7, "push-pull"),
            at("gpiod", 8, 7, "push-pull"),
        ]),
        Vec::leak(vec![
            at("gpiod", 8, 7, "push-pull"),
            at("gpiod", 9, 8, "push-pull"),
        ]),
        Vec::leak(vec![
            at("gpiod", 5, 7, "push-pull"),
            at("gpiod", 9, 7, "push-pull"),
        ]),
        Vec::leak(vec![
            at("gpiod", 8, 7, "push-pull"),
            at("gpiod", 9, 7, "push-pull"),
            at("gpiob", 10, 7, "push-pull"),
        ]),
    ];
    for pins in refused {
        assert_eq!(with_pins(usart3, pins), None, "{pins:?}");
    }
    let gpioc = task_peripheral("gpioc").expect("gpioc");
    assert_eq!(Some(gpioc), with_pins(gpioc, &[]), "a port has no pin");
    let one = Vec::leak(vec![at("gpioc", 1, 0, "push-pull")]);
    assert_eq!(with_pins(gpioc, one), None);
}

/// @relation(SPH-PORT-026, scope=function, role=Verifies)
#[test]
fn each_peripheral_of_the_board_declaration_is_supported() {
    let board = include_str!("../../tests/fixtures/board.toml");
    let mut names = 0;
    let mut in_peripheral = false;
    for line in board.lines() {
        if line.starts_with("[[") {
            in_peripheral = line == "[[peripheral]]";
            continue;
        }
        let Some(name) = line.strip_prefix("name = \"") else {
            continue;
        };
        if !in_peripheral {
            continue;
        }
        let name = name.trim_end_matches('"');
        names += 1;
        assert!(task_peripheral(name).is_some(), "{name} is not supported");
    }
    assert_eq!(names, TASK_PERIPHERALS.len());
}

/// @relation(SPH-CHIP-H7-010, SPH-CHIP-H7-022, scope=function, role=Verifies)
#[test]
fn usart2_takes_pd5_and_pd6_from_the_board() {
    let pins: Vec<(u8, u32, AlternateFunction)> = usart2()
        .pins
        .iter()
        .map(|pin| (pin.pin.port, pin.pin.number, pin.function))
        .collect();
    assert_eq!(
        pins,
        [
            (GPIOD, 5, AlternateFunction::AF7),
            (GPIOD, 6, AlternateFunction::AF7)
        ]
    );
}

/// @relation(SPH-PORT-027, scope=function, role=Verifies)
#[test]
fn a_peripheral_enables_its_clock_and_the_ports_of_its_pins() {
    let enables = clock_enables(&[usart2()]);
    assert_eq!(
        enables,
        ClockEnables {
            ahb4: AHB4_GPIOD,
            apb1l: APB1L_USART2,
            apb1h: 0,
            apb2: 0,
            ahb1: 0,
            ahb3: 0,
            apb4: 0
        }
    );
}

/// @relation(SPH-PORT-027, scope=function, role=Verifies)
#[test]
fn no_peripheral_enables_no_clock() {
    assert_eq!(clock_enables(&[]), NO_CLOCK);
}

/// @relation(SPH-PORT-027, scope=function, role=Verifies)
#[test]
fn only_the_given_peripherals_are_enabled() {
    let gpioc = task_peripheral("gpioc").expect("gpioc is supported");
    assert_eq!(
        clock_enables(&[gpioc]),
        ClockEnables {
            ahb4: AHB4_GPIOC,
            apb1l: 0,
            apb1h: 0,
            apb2: 0,
            ahb1: 0,
            ahb3: 0,
            apb4: 0
        }
    );
    let both = clock_enables(&[gpioc, usart2()]);
    assert_eq!(both.ahb4, AHB4_GPIOC | AHB4_GPIOD);
    assert_eq!(both.apb1l, APB1L_USART2);
}

/// @relation(SPH-PORT-027, scope=function, role=Verifies)
#[test]
fn the_port_clock_follows_the_port_index() {
    for port in GPIOA..=GPIOK {
        let pin = Pin { port, number: 0 };
        assert_eq!(port_clock(pin), 1 << port, "RCC_AHB4ENR.GPIO{port}EN");
    }
}

/// @relation(SPH-CHIP-H7-010, SPH-CHIP-H7-022, scope=function, role=Verifies)
#[test]
fn the_board_pins_of_spi2_i2c2_and_spi1_carry_their_signals() {
    assert_eq!(
        clock_enables(&[spi2()]),
        ClockEnables {
            ahb4: AHB4_GPIOI,
            apb1l: APB1L_SPI2,
            apb1h: 0,
            apb2: 0,
            ahb1: 0,
            ahb3: 0,
            apb4: 0
        }
    );
    let i2c2 = placed(
        "i2c2",
        vec![
            at("gpiof", 1, 4, "open-drain"),
            at("gpiof", 0, 4, "open-drain"),
        ],
    );
    assert_eq!(clock_enables(&[i2c2]).ahb4, AHB4_GPIOF);
    assert_eq!(clock_enables(&[i2c2]).apb1l, APB1L_I2C2);
    assert_eq!(i2c2.pins[0].output, OutputType::OpenDrain);
    assert_eq!(i2c2.speed, Speed::Medium);
    let spi1 = placed(
        "spi1",
        vec![
            at("gpioa", 5, 5, "push-pull"),
            at("gpioa", 6, 5, "push-pull"),
            at("gpiob", 5, 5, "push-pull"),
        ],
    );
    assert_eq!(clock_enables(&[spi1]).ahb4, 0b11, "GPIOA and GPIOB");
    assert_eq!(clock_enables(&[spi1]).apb2, 1 << 12);
}

/// @relation(SPH-CHIP-H7-010, scope=function, role=Verifies)
#[test]
fn gpiod_is_a_port_without_peripheral_pins() {
    let gpiod = task_peripheral("gpiod").expect("gpiod is supported");
    assert!(gpiod.pins.is_empty());
    assert_eq!(clock_enables(&[gpiod]).ahb4, AHB4_GPIOD);
}

/// @relation(SPH-CHIP-H7-010, scope=function, role=Verifies)
#[test]
fn an_alternate_function_is_the_number_of_its_column() {
    assert_eq!(AlternateFunction::AF0.field(), 0);
    assert_eq!(AlternateFunction::AF4.field(), 4);
    assert_eq!(AlternateFunction::AF7.field(), 7);
    assert_eq!(AlternateFunction::AF15.field(), 15);
}

/// @relation(SPH-BLD-016, scope=function, role=Verifies)
#[test]
fn a_pin_of_a_peripheral_of_a_task_is_found() {
    let both = [usart2(), spi2()];
    assert!(
        is_peripheral_pin(&both, "gpiod", 5),
        "PD5 is the console TX"
    );
    assert!(
        is_peripheral_pin(&both, "gpiod", 6),
        "PD6 is the console RX"
    );
    assert!(
        is_peripheral_pin(&both, "gpioi", 1),
        "PI1 is the SPI2 clock"
    );
    assert!(
        !is_peripheral_pin(&both, "gpiod", 9),
        "PD9 is free for a chip select"
    );
    assert!(
        !is_peripheral_pin(&[spi2()], "gpiod", 5),
        "only the given peripherals count"
    );
    assert!(
        !is_peripheral_pin(&both, "gpioz", 5),
        "a name that is no port"
    );
    assert!(
        !is_peripheral_pin(&both, "usart2", 5),
        "a name that is no port"
    );
}

/// @relation(SPH-CHIP-H7-013, scope=function, role=Verifies)
#[test]
fn a_reset_touches_the_peripheral_only_and_not_the_ports_of_its_pins() {
    assert_eq!(
        reset_bits(&usart2()),
        ClockEnables {
            ahb4: 0,
            apb1l: APB1L_USART2,
            apb1h: 0,
            apb2: 0,
            ahb1: 0,
            ahb3: 0,
            apb4: 0
        },
        "USART2RST, and not GPIODRST of its pins"
    );
    let spi1 = task_peripheral("spi1").expect("spi1 is supported");
    assert_eq!(reset_bits(&spi1).apb2, 1 << 12, "SPI1RST");
    let gpioc = task_peripheral("gpioc").expect("gpioc is supported");
    assert_eq!(reset_bits(&gpioc).ahb4, AHB4_GPIOC, "GPIOCRST");
}

/// @relation(SPH-PORT-044, scope=function, role=Verifies)
#[test]
fn the_dma_engines_are_one_peripheral_with_their_clock_on_ahb1() {
    let dma = task_peripheral("dma1").expect("dma1 is supported");
    assert!(dma.pins.is_empty());
    assert_eq!(
        clock_enables(&[dma]),
        ClockEnables {
            ahb4: 0,
            apb1l: 0,
            apb1h: 0,
            apb2: 0,
            ahb1: 0b11,
            ahb3: 0,
            apb4: 0
        },
        "DMA1EN and DMA2EN, which clock DMAMUX1 too"
    );
    assert_eq!(reset_bits(&dma).ahb1, 0b11, "DMA1RST and DMA2RST");
}

/// @relation(SPH-CHIP-H7-015, scope=function, role=Verifies)
#[test]
fn usb2_has_its_clock_its_pins_and_the_usb_supply() {
    let usb = usb2();
    assert_eq!(
        usb.clock.ahb1,
        1 << 27,
        "USB2OTGHSEN, and not the ULPI clock"
    );
    assert!(usb.usb);
    let pins: Vec<(u8, u32, AlternateFunction)> = usb
        .pins
        .iter()
        .map(|alternate| (alternate.pin.port, alternate.pin.number, alternate.function))
        .collect();
    assert_eq!(
        pins,
        [
            (GPIOA, 11, AlternateFunction::AF10),
            (GPIOA, 12, AlternateFunction::AF10)
        ]
    );
    let other = task_peripheral("usb2").expect("usb2");
    let moved = Vec::leak(vec![
        at("gpioa", 11, 10, "push-pull"),
        at("gpiob", 12, 10, "push-pull"),
    ]);
    assert_eq!(
        with_pins(other, moved),
        None,
        "the chip layer accepts only PA11 and PA12"
    );
    let enables = clock_enables(&[usb]);
    assert_eq!(enables.ahb4, 1, "the clock of GPIOA, the port of the pins");
}

/// @relation(SPH-CHIP-H7-015, scope=function, role=Verifies)
#[test]
fn only_a_usb_peripheral_starts_the_usb_clock_and_supply() {
    let usb = usb2();
    let spi = spi2();
    assert!(needs_usb(&[spi, usb]));
    assert!(!needs_usb(&[spi, usart2()]));
    assert!(!needs_usb(&[]));
    for (name, peripheral) in TASK_PERIPHERALS {
        assert_eq!(peripheral.usb, name == "usb2", "{name}");
    }
}

/// @relation(SPH-CHIP-H7-015, scope=function, role=Verifies)
#[test]
fn the_ulpi_clock_of_usb2_is_off_in_sleep_mode() {
    let usb2 = 1 << 27;
    for before in [0, AHB1LP_USB2_ULPI, usb2 | AHB1LP_USB2_ULPI | 0b11] {
        let after = usb_sleep_clocks(before);
        assert_eq!(
            after & AHB1LP_USB2_ULPI,
            0,
            "the ULPI clock is off in sleep"
        );
        assert_eq!(
            after,
            before & !AHB1LP_USB2_ULPI,
            "the other sleep clocks keep their values"
        );
    }
}

/// @relation(SPH-CHIP-H7-015, scope=function, role=Verifies)
#[test]
fn the_usb_supply_is_direct_with_its_detector_on() {
    let ldo = 0b110;
    for before in [ldo, ldo | CR3_USBREGEN, ldo | CR3_USB33DEN | CR3_USBREGEN] {
        let after = usb_supply(before);
        assert_eq!(after & CR3_USBREGEN, 0, "the internal regulator is off");
        assert_eq!(after & CR3_USB33DEN, CR3_USB33DEN, "the detector is on");
        assert_eq!(
            after & 0xFF,
            ldo,
            "the supply bits of the core keep their values"
        );
    }
}

/// @relation(SPH-CHIP-H7-015, scope=function, role=Verifies)
#[test]
fn a_usb_peripheral_with_vbus_sensing_reserves_pa9() {
    let usb = usb2();
    let sensed = with_vbus_detect(usb, Some(true)).expect("usb2 with sensing");
    assert_eq!(
        sensed.vbus_pin,
        Some(Pin {
            port: GPIOA,
            number: 9
        })
    );
    assert!(
        is_peripheral_pin(&[sensed], "gpioa", 9),
        "no other function may use PA9"
    );
    assert_eq!(sensed.pins, usb.pins, "PA9 keeps its reset mode");
    let unsensed = with_vbus_detect(usb, Some(false)).expect("usb2 without sensing");
    assert_eq!(unsensed.vbus_pin, None);
    assert!(!is_peripheral_pin(&[unsensed], "gpioa", 9), "PA9 is free");
}

/// @relation(SPH-BLD-022, scope=function, role=Verifies)
#[test]
fn only_a_usb_peripheral_states_its_vbus_sensing() {
    let usb = task_peripheral("usb2").expect("usb2");
    assert_eq!(with_vbus_detect(usb, None), None, "usb2 must state it");
    let spi = task_peripheral("spi2").expect("spi2");
    assert_eq!(with_vbus_detect(spi, None), Some(spi));
    for detect in [false, true] {
        assert_eq!(
            with_vbus_detect(spi, Some(detect)),
            None,
            "spi2 has no VBUS sensing"
        );
    }
}

/// @relation(SPH-CHIP-H7-016, scope=function, role=Verifies)
#[test]
fn iwdg1_is_a_task_peripheral_with_no_clock_pins_or_reset() {
    let iwdg = task_peripheral("iwdg1").expect("iwdg1 is supported");
    assert_eq!(
        clock_enables(&[iwdg]),
        NO_CLOCK,
        "LSI clocks it, and no enable bit"
    );
    assert_eq!(reset_bits(&iwdg), NO_CLOCK, "no reset bit");
    assert!(iwdg.pins.is_empty());
    assert!(!iwdg.usb);
}

/// @relation(SPH-CHIP-H7-017, scope=function, role=Verifies)
#[test]
fn sdmmc1_has_its_ahb3_clock_and_six_fast_pins() {
    let sdmmc = sdmmc1();
    assert_eq!(sdmmc.clock.ahb3, 1 << 16, "SDMMC1EN");
    assert_eq!(reset_bits(&sdmmc).ahb3, 1 << 16, "SDMMC1RST");
    let pins: Vec<(u8, u32)> = sdmmc
        .pins
        .iter()
        .map(|alternate| (alternate.pin.port, alternate.pin.number))
        .collect();
    assert_eq!(
        pins,
        [
            (GPIOC, 12),
            (GPIOD, 2),
            (GPIOC, 8),
            (GPIOC, 9),
            (GPIOC, 10),
            (GPIOC, 11)
        ]
    );
    for alternate in sdmmc.pins {
        assert_eq!(alternate.function, AlternateFunction::AF12);
        assert_eq!(alternate.output, OutputType::PushPull);
    }
    assert_eq!(sdmmc.speed, Speed::VeryHigh);
    let enables = clock_enables(&[sdmmc]);
    assert_eq!(enables.ahb4, 0b1100, "the clocks of GPIOC and GPIOD");
}

/// @relation(SPH-BLD-025, scope=function, role=Verifies)
#[test]
fn a_card_controller_takes_its_card_detect_pin() {
    let sdmmc = sdmmc1();
    let detected = with_card_detect(sdmmc, Some(("gpiob", 8))).expect("a card controller");
    assert_eq!(
        detected.input_pin,
        Some(Pin {
            port: GPIOB,
            number: 8
        })
    );
    assert!(
        is_peripheral_pin(&[detected], "gpiob", 8),
        "no other function"
    );
    assert_eq!(
        clock_enables(&[detected]).ahb4 & 0b10,
        0b10,
        "the clock of GPIOB"
    );
    assert_eq!(with_card_detect(sdmmc, None), Some(sdmmc));
    assert_eq!(
        with_card_detect(sdmmc, Some(("spi2", 8))),
        None,
        "not a port"
    );
    let spi = spi2();
    assert_eq!(
        with_card_detect(spi, Some(("gpiob", 8))),
        None,
        "not a card controller"
    );
    assert_eq!(with_card_detect(spi, None), Some(spi));
}

/// @relation(SPH-BLD-026, SPH-BLD-027, scope=function, role=Verifies)
#[test]
fn the_pins_of_a_port_are_the_pins_of_the_counted_peripherals() {
    let sdmmc = sdmmc1();
    let gpioc = task_peripheral("gpioc").expect("gpioc");
    let card_pins = 0b1_1111 << 8;
    assert_eq!(
        port_pins(&[gpioc, sdmmc], &[true, true], "gpioc"),
        card_pins
    );
    assert_eq!(
        port_pins(&[gpioc, sdmmc], &[true, false], "gpioc"),
        0,
        "not counted"
    );
    assert_eq!(
        port_pins(&[gpioc, sdmmc], &[true, true], "gpiod"),
        1 << 2,
        "CMD on PD2"
    );
    let detected = with_card_detect(sdmmc, Some(("gpioc", 13))).expect("a card controller");
    assert_eq!(
        port_pins(&[detected], &[true], "gpioc"),
        card_pins | 1 << 13,
        "the card detect pin"
    );
    assert_eq!(gpioc.gpio, Some(GPIOC));
    assert_eq!(sdmmc.gpio, None);
}

/// @relation(SPH-BLD-027, scope=function, role=Verifies)
#[test]
fn the_chip_layer_isolates_only_whole_ports() {
    const { assert!(!ISOLATES_EACH_PIN) };
}

/// @relation(SPH-BLD-033, scope=function, role=Verifies)
#[test]
fn each_gpio_port_has_16_pins_and_another_name_has_none() {
    assert_eq!(pin_count("gpioa"), 16);
    assert_eq!(pin_count("gpiok"), 16);
    assert_eq!(pin_count("spi1"), 0);
}

/// The Ethernet MAC with the RMII pins of the NUCLEO-H753ZI.
fn eth() -> TaskPeripheral {
    placed(
        "eth",
        vec![
            at("gpioa", 1, 11, "push-pull"),
            at("gpioa", 2, 11, "push-pull"),
            at("gpioc", 1, 11, "push-pull"),
            at("gpioa", 7, 11, "push-pull"),
            at("gpioc", 4, 11, "push-pull"),
            at("gpioc", 5, 11, "push-pull"),
            at("gpiog", 11, 11, "push-pull"),
            at("gpiog", 13, 11, "push-pull"),
            at("gpiob", 13, 11, "push-pull"),
        ],
    )
}

/// @relation(SPH-CHIP-H7-024, SPH-PORT-027, scope=function, role=Verifies)
#[test]
fn eth_enables_the_mac_and_its_transmit_and_receive_clocks() {
    let enables = clock_enables(&[eth()]);
    assert_eq!(enables.ahb1, (1 << 15) | (1 << 16) | (1 << 17));
    assert_eq!(
        enables.ahb4, 0b100_0111,
        "GPIOA, GPIOB, GPIOC and GPIOG of its pins"
    );
    assert_eq!((enables.apb1l, enables.apb2, enables.ahb3), (0, 0, 0));
}

/// @relation(SPH-CHIP-H7-025, SPH-CHIP-H7-022, scope=function, role=Verifies)
#[test]
fn eth_takes_the_rmii_pins_on_af11_and_refuses_another_function() {
    let peripheral = eth();
    assert_eq!(peripheral.pins.len(), peripheral.signals.len());
    let eth = task_peripheral("eth").expect("eth is supported");
    let mut wrong = vec![at("gpioa", 1, 0, "push-pull")];
    wrong.extend_from_slice(&peripheral.pins[1..]);
    assert!(with_pins(eth, Vec::leak(wrong)).is_none(), "REF_CLK on AF0");
    let mut short = peripheral.pins.to_vec();
    short.pop();
    assert!(with_pins(eth, Vec::leak(short)).is_none(), "no TXD1");
}

/// @relation(SPH-CHIP-H7-026, SPH-CHIP-H7-013, scope=function, role=Verifies)
#[test]
fn eth_resets_with_eth1macrst_alone() {
    assert_eq!(
        reset_bits(&eth()),
        ClockEnables {
            ahb4: 0,
            apb1l: 0,
            apb1h: 0,
            apb2: 0,
            ahb1: 1 << 15,
            ahb3: 0,
            apb4: 0
        },
        "bits 16 and 17 of RCC_AHB1RSTR are reserved"
    );
}

/// @relation(SPH-CHIP-H7-013, scope=function, role=Verifies)
#[test]
fn each_other_peripheral_resets_at_the_positions_of_its_clock_bits() {
    for (name, peripheral) in TASK_PERIPHERALS {
        if name != "eth" {
            assert_eq!(peripheral.reset, peripheral.clock, "{name}");
        }
    }
}

/// @relation(SPH-CHIP-H7-027, SPH-CHIP-H7-029, scope=function, role=Verifies)
#[test]
fn only_eth_selects_rmii_and_the_selection_keeps_the_other_bits() {
    assert!(needs_ethernet(&[usart2(), eth()]));
    assert!(!needs_ethernet(&[usart2(), usb2(), sdmmc1()]));
    assert_eq!(rmii_selection(0), 0b100 << 21);
    assert_eq!(rmii_selection(0xFFFF_FFFF), !(0b011 << 21));
    assert_eq!(
        rmii_selection(0x0060_0001),
        0x0080_0001,
        "other values cleared"
    );
}

/// @relation(SPH-CHIP-H7-028, scope=function, role=Verifies)
#[test]
fn eth_pins_run_at_high_speed() {
    assert_eq!(eth().speed, Speed::High);
    assert_eq!(Speed::High.field(), 0b10);
    assert_eq!(Speed::Medium.field(), 0b01);
    assert_eq!(Speed::VeryHigh.field(), 0b11);
}

/// @relation(SPH-CHIP-H7-032, SPH-PORT-084, scope=function, role=Verifies)
#[test]
fn eth_takes_a_link_of_100_mbit_s_and_no_other_peripheral_takes_a_link() {
    assert!(with_link(eth(), Some((100, true))).is_some());
    assert!(with_link(eth(), Some((100, false))).is_some());
    assert!(
        with_link(eth(), Some((10, true))).is_none(),
        "ES0392 2.26.20"
    );
    assert!(with_link(eth(), None).is_none(), "eth needs its link");
    let usart3 = task_peripheral("usart3").expect("usart3");
    assert!(with_link(usart3, None).is_some());
    assert!(with_link(usart3, Some((100, true))).is_none());
}

/// @relation(SPH-CHIP-H7-040, SPH-PORT-027, SPH-CHIP-H7-013, scope=function, role=Verifies)
#[test]
fn fdcan_is_one_peripheral_with_fdcanen_and_fdcanrst_and_no_pin() {
    let fdcan = task_peripheral("fdcan").expect("fdcan is supported");
    let bit8 = ClockEnables {
        ahb4: 0,
        apb1l: 0,
        apb1h: 1 << 8,
        apb2: 0,
        ahb1: 0,
        ahb3: 0,
        apb4: 0,
    };
    assert_eq!(fdcan.clock, bit8, "FDCANEN in RCC_APB1HENR");
    assert_eq!(reset_bits(&fdcan), bit8, "FDCANRST in RCC_APB1HRSTR");
    assert!(fdcan.signals.is_empty(), "no pin of a transceiver");
    assert!(with_pins(fdcan, &[]).is_some(), "a board states no pin");
    assert_eq!(clock_enables(&[fdcan]), bit8, "no GPIO port");
}

/// @relation(SPH-CHIP-H7-040, scope=function, role=Verifies)
#[test]
fn no_task_owns_one_fdcan_controller_alone() {
    assert!(task_peripheral("fdcan1").is_none());
    assert!(task_peripheral("fdcan2").is_none());
}
