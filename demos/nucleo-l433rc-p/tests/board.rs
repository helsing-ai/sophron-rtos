// @relation(BOARD-NUCLEO-L4-001, BOARD-NUCLEO-L4-002, BOARD-NUCLEO-L4-003, BOARD-NUCLEO-L4-004, BOARD-NUCLEO-L4-005, BOARD-NUCLEO-L4-006, BOARD-NUCLEO-L4-007, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the board declaration of the NUCLEO-L433RC-P against its requirements and the STM32L4
//! chip layer.
#![allow(
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code panics to report a failure"
)]

use hs_sophron_build::{Catalogue, parse_board};
use hs_sophron_chip_stm32l4::{
    BoardPin, PllSource, board_pin, controlled_pin, pll_source, task_peripheral, with_pins,
};
use std::path::Path;

const BOARD: &str = include_str!("../../../boards/nucleo-l4/nucleo-l433rc-p.toml");

fn board() -> hs_sophron_build::Board {
    parse_board(BOARD, "nucleo-l4").expect("the declaration parses")
}

/// @relation(BOARD-NUCLEO-L4-001, scope=function, role=Verifies)
#[test]
fn the_board_is_the_only_board_of_its_family_with_its_image_areas() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../boards");
    let catalogue = Catalogue::load(&root, "nucleo-l4", &[String::from("nucleo-l433rc-p")])
        .expect("the family and the board load");
    let family_files = std::fs::read_dir(root.join("nucleo-l4"))
        .expect("the family directory")
        .count();
    assert_eq!(family_files, 2, "the family file and one board");
    let board = board();
    assert_eq!(board.architecture, "armv7m-hf");
    assert_eq!(board.chip, "stm32l4");
    assert_eq!(
        (board.kernel_code.base, board.kernel_code.size),
        (0x0800_0000, 0x1_0000)
    );
    assert_eq!(
        (board.kernel_data.base, board.kernel_data.size),
        (0x2000_0100, 0x5F00)
    );
    let task_code = catalogue.family.task_code;
    assert_eq!(
        (task_code.base, task_code.base + task_code.size),
        (0x0801_0000, 0x0804_0000)
    );
    let task_data = catalogue.family.task_data;
    assert_eq!(
        (task_data.base, task_data.base + task_data.size),
        (0x2000_6000, 0x2001_0000)
    );
    assert_eq!((board.support, board.support_target), (Some(1), Some(1)));
}

/// @relation(BOARD-NUCLEO-L4-002, scope=function, role=Verifies)
#[test]
fn the_board_states_no_oscillator_and_the_pll_runs_on_the_hsi16() {
    assert!(board().oscillator.is_none());
    assert_eq!(pll_source(None), PllSource::Hsi16);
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

/// @relation(BOARD-NUCLEO-L4-003, scope=function, role=Verifies)
#[test]
fn the_console_is_usart2_on_pa2_and_pa3() {
    let board = board();
    let usart2 = board
        .peripherals
        .iter()
        .find(|peripheral| peripheral.name == "usart2")
        .expect("USART2 is declared");
    assert_eq!(
        (usart2.base, usart2.size, usart2.irq),
        (0x4000_4400, 0x400, Some(38))
    );
    let pins: Vec<_> = board
        .pins_of("usart2")
        .iter()
        .map(|pin| {
            (
                pin.port.as_str(),
                pin.pin,
                pin.function,
                pin.output.as_str(),
            )
        })
        .collect();
    assert_eq!(
        pins,
        [("gpioa", 2, 7, "push-pull"), ("gpioa", 3, 7, "push-pull")]
    );
    let served = task_peripheral("usart2").expect("served");
    assert!(with_pins(served, Vec::leak(pins_of("usart2"))).is_some());
}

/// @relation(BOARD-NUCLEO-L4-004, scope=function, role=Verifies)
#[test]
fn the_controlled_pin_is_pb13_low_with_the_pull_down_and_no_task_owns_its_port() {
    let board = board();
    let [pin] = board.controlled_pins.as_slice() else {
        panic!("one controlled pin");
    };
    assert_eq!(
        (
            pin.port.as_str(),
            pin.pin,
            pin.level.as_str(),
            pin.pull.as_str()
        ),
        ("gpiob", 13, "low", "down")
    );
    assert!(controlled_pin(&pin.port, u32::from(pin.pin), &pin.level, &pin.pull).is_some());
    assert!(board.safe_state_stops.is_empty());
    assert!(
        !board
            .peripherals
            .iter()
            .any(|peripheral| peripheral.name == "gpiob")
    );
    assert!(BOARD.contains("PB13 drives the green LED LD4"));
}

/// @relation(BOARD-NUCLEO-L4-005, scope=function, role=Verifies)
#[test]
fn the_user_button_is_on_gpioc_that_a_task_can_own() {
    let board = board();
    assert!(
        board
            .peripherals
            .iter()
            .any(|peripheral| peripheral.name == "gpioc")
    );
    assert!(BOARD.contains("pin 13 reads the blue user button B1, high while B1 is pressed"));
}

/// @relation(BOARD-NUCLEO-L4-006, scope=function, role=Verifies)
#[test]
fn no_task_owns_gpioa_so_the_smps_switch_stays_open() {
    let board = board();
    assert!(
        !board
            .peripherals
            .iter()
            .any(|peripheral| peripheral.name == "gpioa")
    );
    for pin in board.pins_of("usart2") {
        assert!(!(pin.port == "gpioa" && [4, 7].contains(&pin.pin)));
    }
}

/// @relation(BOARD-NUCLEO-L4-007, scope=function, role=Verifies)
#[test]
fn the_probe_rs_chip_name_is_stated() {
    assert!(BOARD.contains("`probe-rs` names the chip `STM32L433RC`"));
    const { assert!(!hs_sophron_chip_stm32l4::STARTS_ROM_BOOTLOADER) };
}
