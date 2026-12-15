// @relation(BOARD-U5-IOT-001, BOARD-U5-IOT-002, BOARD-U5-IOT-003, BOARD-U5-IOT-004, BOARD-U5-IOT-005, BOARD-U5-IOT-006, BOARD-U5-IOT-007, BOARD-U5-IOT-008, BOARD-U5-IOT-009, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the board declaration of the B-U585I-IOT02A against its requirements and the STM32U5
//! chip layer.
#![allow(
    clippy::expect_used,
    missing_docs,
    reason = "test code panics to report a failure"
)]

use hs_sophron_build::{Catalogue, parse_board};
use hs_sophron_chip_stm32u5::{
    BoardPin, board_pin, controlled_pin, interrupt_line, oscillator, task_peripheral, with_pins,
};
use std::path::Path;

const BOARD: &str = include_str!("../../../boards/disco-u5/b-u585i-iot02a.toml");

fn board() -> hs_sophron_build::Board {
    parse_board(BOARD, "disco-u5").expect("the declaration parses")
}

/// @relation(BOARD-U5-IOT-001, scope=function, role=Verifies)
#[test]
fn the_board_is_the_only_board_of_its_family_with_its_image_areas() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../boards");
    let catalogue = Catalogue::load(&root, "disco-u5", &[String::from("b-u585i-iot02a")])
        .expect("the family and the board load");
    let family_files = std::fs::read_dir(root.join("disco-u5"))
        .expect("the family directory")
        .count();
    assert_eq!(family_files, 2, "the family file and one board");
    let board = board();
    assert_eq!(board.architecture, "armv8m-hf");
    assert_eq!(board.chip, "stm32u5");
    assert_eq!(
        (board.kernel_code.base, board.kernel_code.size),
        (0x0C00_0000, 128 * 1024)
    );
    assert_eq!(
        (board.kernel_data.base, board.kernel_data.size),
        (0x3000_0000, 64 * 1024)
    );
    let code = catalogue.family.task_code;
    assert_eq!((code.base, code.size), (0x0C02_0000, 896 * 1024));
    let data = catalogue.family.task_data;
    assert_eq!((data.base, data.size), (0x3001_0000, 704 * 1024));
    assert!(BOARD.contains("support = 2"));
}

/// @relation(BOARD-U5-IOT-002, scope=function, role=Verifies)
#[test]
fn the_declaration_states_the_option_bytes() {
    for fact in [
        "TZEN = 1",
        "RDP level 0",
        "SECBOOTADD0 = 0x0C000000",
        "BOOT_LOCK = 0",
        "NSBOOTADD1 = 0x0BF90000",
        "SRAM2_ECC = 1, SRAM3_ECC = 1",
    ] {
        assert!(BOARD.contains(fact), "{fact}");
    }
}

/// @relation(BOARD-U5-IOT-003, scope=function, role=Verifies)
#[test]
fn the_board_states_no_oscillator() {
    assert!(board().oscillator.is_none());
    assert_eq!(
        oscillator(16_000_000, "crystal"),
        None,
        "the chip layer serves none"
    );
}

/// Gives the chip layer form of the pins that the board states for `name`.
fn pins_of(name: &str) -> Vec<BoardPin> {
    board()
        .pins_of(name)
        .iter()
        .map(|pin| {
            board_pin(
                &pin.port,
                u32::from(pin.pin),
                u32::from(pin.function),
                &pin.output,
            )
            .expect("a pin of the chip")
        })
        .collect()
}

/// @relation(BOARD-U5-IOT-004, scope=function, role=Verifies)
#[test]
fn the_console_is_usart1_on_pa9_and_pa10() {
    let usart1 = board().peripheral("usart1").cloned().expect("usart1");
    assert_eq!(
        (usart1.base, usart1.size, usart1.irq),
        (0x5001_3800, 0x400, Some(61))
    );
    let pins: Vec<(String, u8, u8, String)> = board()
        .pins_of("usart1")
        .iter()
        .map(|pin| (pin.port.clone(), pin.pin, pin.function, pin.output.clone()))
        .collect();
    assert_eq!(
        pins,
        [
            (String::from("gpioa"), 9, 7, String::from("push-pull")),
            (String::from("gpioa"), 10, 7, String::from("push-pull"))
        ]
    );
    let peripheral = task_peripheral("usart1").expect("usart1");
    assert!(with_pins(peripheral, Vec::leak(pins_of("usart1"))).is_some());
}

/// @relation(BOARD-U5-IOT-005, scope=function, role=Verifies)
#[test]
fn the_controlled_pin_is_ph6_high_with_the_pull_up_and_no_task_owns_gpioh() {
    let board = board();
    let pins: Vec<(String, u8, String, String)> = board
        .controlled_pins
        .iter()
        .map(|pin| {
            (
                pin.port.clone(),
                pin.pin,
                pin.level.clone(),
                pin.pull.clone(),
            )
        })
        .collect();
    assert_eq!(
        pins,
        [(
            String::from("gpioh"),
            6,
            String::from("high"),
            String::from("up")
        )]
    );
    assert!(controlled_pin("gpioh", 6, "high", "up").is_some());
    assert!(board.peripheral("gpioh").is_none());
    assert!(board.peripheral("gpioe").is_some());
    assert!(BOARD.contains("PE13 drives the blue LED LD2, which is on when PE13 is high"));
}

/// @relation(BOARD-U5-IOT-006, scope=function, role=Verifies)
#[test]
fn the_button_is_pc13_on_both_edges_and_interrupt_24() {
    assert!(board().peripheral("gpioc").is_some());
    let line = board().interrupt_line("button").cloned().expect("button");
    assert_eq!((line.port.as_str(), line.pin, line.irq), ("gpioc", 13, 24));
    assert_eq!(line.edge, "both");
    assert!(interrupt_line("exti", "gpioc", 13, "both", 24).is_some());
    assert!(BOARD.contains("the blue user button B3 drives PC13"));
}

/// @relation(BOARD-U5-IOT-008, scope=function, role=Verifies)
#[test]
fn the_sensor_bus_is_i2c2_on_ph4_and_ph5_with_the_four_sensors() {
    let board = board();
    let i2c2 = board.peripheral("i2c2").cloned().expect("i2c2");
    assert_eq!(
        (i2c2.base, i2c2.size, i2c2.irq),
        (0x5000_5800, 0x400, Some(57))
    );
    let pins: Vec<(String, u8, u8, String)> = board
        .pins_of("i2c2")
        .iter()
        .map(|pin| (pin.port.clone(), pin.pin, pin.function, pin.output.clone()))
        .collect();
    assert_eq!(
        pins,
        [
            (String::from("gpioh"), 4, 4, String::from("open-drain")),
            (String::from("gpioh"), 5, 4, String::from("open-drain"))
        ]
    );
    let peripheral = task_peripheral("i2c2").expect("i2c2");
    assert!(with_pins(peripheral, Vec::leak(pins_of("i2c2"))).is_some());
    let devices: Vec<(String, String, u8)> = board
        .i2c_devices
        .iter()
        .map(|device| (device.name.clone(), device.bus.clone(), device.address))
        .collect();
    let on_i2c2 = |name: &str, address: u8| (String::from(name), String::from("i2c2"), address);
    assert_eq!(
        devices,
        [
            on_i2c2("imu", 0x6B),
            on_i2c2("magnetometer", 0x1E),
            on_i2c2("barometer", 0x5D),
            on_i2c2("hygrometer", 0x5F)
        ]
    );
    for stated in [
        "error interrupt 58",
        "light sensor at 0x10",
        "STSAFE-A110 at 0x20",
        "VL53L5CX at 0x29",
        "TCPP03 at 0x34",
        "M24256-DRE EEPROM at 0x56, and its identification page at 0x5E",
    ] {
        assert!(BOARD.contains(stated), "the comment states the {stated}");
    }
}

/// @relation(BOARD-U5-IOT-009, scope=function, role=Verifies)
#[test]
fn the_data_ready_lines_are_on_rising_edges_and_no_task_owns_their_ports() {
    let board = board();
    for (name, port, pin, irq) in [
        ("imu_ready", "gpioe", 11, 22),
        ("magnetometer_ready", "gpiod", 10, 21),
        ("barometer_ready", "gpiog", 2, 13),
    ] {
        let line = board.interrupt_line(name).cloned().expect(name);
        assert_eq!(
            (line.port.as_str(), line.pin, line.irq, line.edge.as_str()),
            (port, pin, irq, "rising"),
            "{name}"
        );
        assert!(
            interrupt_line("exti", port, pin, "rising", irq).is_some(),
            "{name}"
        );
    }
    assert!(board.peripheral("gpiod").is_none());
    assert!(board.peripheral("gpiog").is_none());
}

/// @relation(BOARD-U5-IOT-007, scope=function, role=Verifies)
#[test]
fn a_debug_build_halts_and_the_probe_rs_chip_name_is_stated() {
    assert!(!board().debug_bootloader());
    assert!(BOARD.contains("`probe-rs` names the chip `STM32U585AIIx`"));
}
