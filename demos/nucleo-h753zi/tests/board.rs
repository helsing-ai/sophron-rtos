// @relation(BOARD-NUCLEO-H7-001, BOARD-NUCLEO-H7-002, BOARD-NUCLEO-H7-003, BOARD-NUCLEO-H7-004, BOARD-NUCLEO-H7-005, BOARD-NUCLEO-H7-006, BOARD-NUCLEO-H7-007, BOARD-NUCLEO-H7-008, BOARD-NUCLEO-H7-009, BOARD-NUCLEO-H7-010, BOARD-NUCLEO-H7-011, BOARD-NUCLEO-H7-012, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the board declaration of the NUCLEO-H753ZI against its requirements and the STM32H7x3
//! chip layer.
#![allow(
    clippy::expect_used,
    missing_docs,
    reason = "test code panics to report a failure"
)]

use hs_sophron_build::{Catalogue, parse_board};
use hs_sophron_chip_stm32h7x3::{
    BoardPin, board_pin, controlled_pin, interrupt_line, oscillator, task_peripheral, with_link,
    with_pins,
};
use std::path::Path;

const BOARD: &str = include_str!("../../../boards/nucleo-h7/nucleo-h753zi.toml");

fn board() -> hs_sophron_build::Board {
    parse_board(BOARD, "nucleo-h7").expect("the declaration parses")
}

/// @relation(BOARD-NUCLEO-H7-001, scope=function, role=Verifies)
#[test]
fn the_board_is_the_only_board_of_its_family_with_its_image_areas() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../boards");
    let catalogue = Catalogue::load(&root, "nucleo-h7", &[String::from("nucleo-h753zi")])
        .expect("the family and the board load");
    let family_files = std::fs::read_dir(root.join("nucleo-h7"))
        .expect("the family directory")
        .count();
    assert_eq!(family_files, 2, "the family file and one board");
    let board = board();
    assert_eq!(board.architecture, "armv7m-hf");
    assert_eq!(board.chip, "stm32h7x3");
    assert_eq!(
        (board.kernel_code.base, board.kernel_code.size),
        (0x0800_0000, 0x2_0000)
    );
    assert_eq!(
        (board.kernel_data.base, board.kernel_data.size),
        (0x2001_0000, 0x1_0000)
    );
    let task_data = catalogue.family.task_data;
    assert_eq!((task_data.base, task_data.size), (0x2400_0000, 0x8_0000));
    assert!(catalogue.family.task_code.base > board.kernel_code.base);
}

/// @relation(BOARD-NUCLEO-H7-002, scope=function, role=Verifies)
#[test]
fn the_oscillator_is_an_8_mhz_external_clock_that_the_chip_layer_serves() {
    let declared = board().oscillator.expect("an oscillator");
    assert_eq!(declared.frequency_hz, 8_000_000);
    assert_eq!(declared.mode, "external");
    let served = oscillator(declared.frequency_hz, &declared.mode).expect("served");
    assert!(served.bypass);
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

/// @relation(BOARD-NUCLEO-H7-003, scope=function, role=Verifies)
#[test]
fn the_console_is_usart3_on_pd8_and_pd9() {
    let usart3 = board().peripheral("usart3").cloned().expect("usart3");
    assert_eq!(
        (usart3.base, usart3.size, usart3.irq),
        (0x4000_4800, 0x400, Some(39))
    );
    let pins: Vec<(String, u8, u8, String)> = board()
        .pins_of("usart3")
        .iter()
        .map(|pin| (pin.port.clone(), pin.pin, pin.function, pin.output.clone()))
        .collect();
    assert_eq!(
        pins,
        [
            (String::from("gpiod"), 8, 7, String::from("push-pull")),
            (String::from("gpiod"), 9, 7, String::from("push-pull"))
        ]
    );
    let peripheral = task_peripheral("usart3").expect("usart3");
    assert!(with_pins(peripheral, Vec::leak(pins_of("usart3"))).is_some());
}

/// @relation(BOARD-NUCLEO-H7-004, BOARD-NUCLEO-H7-008, scope=function, role=Verifies)
#[test]
fn the_leds_and_the_button_are_on_ports_that_a_task_can_own() {
    for name in ["gpiob", "gpioc"] {
        assert!(board().peripheral(name).is_some(), "{name}");
        let peripheral = task_peripheral(name).expect("a port of the chip");
        assert!(with_pins(peripheral, Vec::leak(pins_of(name))).is_some());
    }
    let line = board().interrupt_line("button").cloned().expect("button");
    assert_eq!((line.port.as_str(), line.pin, line.irq), ("gpioc", 13, 40));
    assert_eq!(line.edge, "both");
    assert!(interrupt_line("exti", "gpioc", 13, "both", 40).is_some());
}

/// @relation(BOARD-NUCLEO-H7-005, scope=function, role=Verifies)
#[test]
fn the_controlled_pin_is_pe1_low_with_the_pull_down_and_no_task_owns_its_port() {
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
            String::from("gpioe"),
            1,
            String::from("low"),
            String::from("down")
        )]
    );
    assert!(controlled_pin("gpioe", 1, "low", "down").is_some());
    assert!(board.safe_state_stops.is_empty());
    assert!(board.peripheral("gpioe").is_none());
}

/// @relation(BOARD-NUCLEO-H7-006, scope=function, role=Verifies)
#[test]
fn a_debug_build_halts_and_the_probe_rs_chip_name_is_stated() {
    assert!(!board().debug_bootloader());
    assert!(BOARD.contains("`probe-rs` names the chip `STM32H753ZI`"));
}

/// @relation(BOARD-NUCLEO-H7-007, scope=function, role=Verifies)
#[test]
fn the_board_gives_no_peripheral_that_it_lacks() {
    let board = board();
    for name in [
        "spi2", "sdmmc1", "fdcan1", "fdcan2", "gpioa", "gpiog", "gpioi", "gpioj", "gpiok",
    ] {
        assert!(board.peripheral(name).is_none(), "{name}");
    }
    for pin in &board.controlled_pins {
        assert!(!["gpioi", "gpioj", "gpiok"].contains(&pin.port.as_str()));
    }
}

/// The RMII pins of the board, each with its signal in the order of the chip layer.
const RMII: [(&str, u8); 9] = [
    ("gpioa", 1),
    ("gpioa", 2),
    ("gpioc", 1),
    ("gpioa", 7),
    ("gpioc", 4),
    ("gpioc", 5),
    ("gpiog", 11),
    ("gpiog", 13),
    ("gpiob", 13),
];

/// @relation(BOARD-NUCLEO-H7-009, scope=function, role=Verifies)
#[test]
fn the_ethernet_mac_is_declared_with_its_rmii_pins_on_af11() {
    let board = board();
    let eth = board.peripheral("eth").cloned().expect("eth");
    assert_eq!(
        (eth.base, eth.size, eth.irq),
        (0x4002_8000, 0x2000, Some(61))
    );
    assert_eq!(eth.bus_master.as_deref(), Some("own"));
    let pins: Vec<(String, u8, u8, String)> = board
        .pins_of("eth")
        .iter()
        .map(|pin| (pin.port.clone(), pin.pin, pin.function, pin.output.clone()))
        .collect();
    let expected: Vec<(String, u8, u8, String)> = RMII
        .iter()
        .map(|(port, pin)| (String::from(*port), *pin, 11, String::from("push-pull")))
        .collect();
    assert_eq!(pins, expected);
    let peripheral = task_peripheral("eth").expect("eth");
    assert!(with_pins(peripheral, Vec::leak(pins_of("eth"))).is_some());
    for pin in &board.peripheral_pins {
        let rmii = RMII.contains(&(pin.port.as_str(), pin.pin));
        assert_eq!(rmii, pin.peripheral == "eth", "{pin:?}");
    }
}

/// @relation(BOARD-NUCLEO-H7-010, scope=function, role=Verifies)
#[test]
fn the_phy_is_a_lan8742a_at_mdio_address_0_with_its_clock_on_pa1() {
    assert!(BOARD.contains("LAN8742A PHY at MDIO address 0"));
    assert!(BOARD.contains("50 MHz reference clock to PA1"));
    let board = board();
    let first = board.pins_of("eth").first().cloned().expect("a pin");
    assert_eq!((first.port.as_str(), first.pin), ("gpioa", 1), "REF_CLK");
}

/// @relation(BOARD-NUCLEO-H7-011, scope=function, role=Verifies)
#[test]
fn the_link_is_100_mbit_s_full_duplex_and_the_chip_layer_serves_it() {
    let eth = board().peripheral("eth").cloned().expect("eth");
    let link = eth.link().expect("a link");
    assert_eq!((link.speed_mbps, link.full_duplex), (100, true));
    let peripheral = task_peripheral("eth").expect("eth");
    assert!(with_link(peripheral, Some((link.speed_mbps, link.full_duplex))).is_some());
}

/// @relation(BOARD-NUCLEO-H7-012, BOARD-NUCLEO-H7-007, scope=function, role=Verifies)
#[test]
fn the_board_gives_the_fdcan_block_in_one_region_with_no_pin() {
    let board = board();
    let fdcan = board.peripheral("fdcan").expect("fdcan");
    assert_eq!((fdcan.base, fdcan.size), (0x4000_A000, 0x1000));
    assert_eq!(
        fdcan.base % fdcan.size,
        0,
        "one region of the memory protection unit"
    );
    assert!(pins_of("fdcan").is_empty(), "no transceiver");
    let peripheral = task_peripheral("fdcan").expect("the chip layer supports fdcan");
    assert!(with_pins(peripheral, &[]).is_some());
}
