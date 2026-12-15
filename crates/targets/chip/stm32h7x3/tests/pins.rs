// @relation(SPH-CHIP-H7-002, SPH-CHIP-H7-001, SPH-CHIP-H7-010, SPH-SUP-010, SPH-CHIP-H7-012, SPH-PORT-059, SPH-PORT-058, SPH-PORT-062, SPH-PORT-070, SPH-CHIP-H7-022, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the controlled pins of a board and of the peripherals that the chip layer uses.
#![allow(
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code panics to report a failure"
)]

use hs_sophron_chip_stm32h7x3::{
    BoardPin, ControlledPin, TASK_PERIPHERALS, board_pin, controlled_pin, task_peripheral,
    with_pins,
};

/// The board declaration of the tests: the actuator outputs PE9, PE11, PJ9 and PE14, and the arming
/// output PE5, each low with the pull-down.
const BOARD: &str = include_str!("fixtures/board.toml");

/// Gives the controlled pins of the board declaration, as the build tool gives them.
fn controlled_pins() -> Vec<ControlledPin> {
    let mut pins = Vec::new();
    let mut port = "";
    let mut number = 0;
    let mut level = "";
    let mut inside = false;
    for line in BOARD.lines() {
        if line.starts_with("[[") {
            inside = line == "[[controlled_pin]]";
            continue;
        }
        if !inside {
            continue;
        }
        if let Some(value) = line.strip_prefix("port = \"") {
            port = value.trim_end_matches('"');
        } else if let Some(value) = line.strip_prefix("pin = ") {
            number = value.parse().expect("a pin number");
        } else if let Some(value) = line.strip_prefix("level = \"") {
            level = value.trim_end_matches('"');
        } else if let Some(value) = line.strip_prefix("pull = \"") {
            let pull = value.trim_end_matches('"');
            pins.push(controlled_pin(port, number, level, pull).expect("a supported pin"));
        }
    }
    pins
}

/// Gives the value of `key` in the lines of one entry of the board declaration.
fn value<'a>(entry: &[&'a str], key: &str) -> &'a str {
    entry
        .iter()
        .find_map(|item| item.strip_prefix(key))
        .expect("a key of the entry")
        .trim_matches('"')
}

/// Gives the peripheral and the pin of one `[[peripheral_pin]]` entry.
fn pin_of(entry: &[&str]) -> (String, BoardPin) {
    let number = value(entry, "pin = ").parse().expect("a pin number");
    let function = value(entry, "function = ").parse().expect("a function");
    let pin = board_pin(
        value(entry, "port = "),
        number,
        function,
        value(entry, "output = "),
    )
    .expect("a pin of the chip");
    (value(entry, "peripheral = ").to_owned(), pin)
}

/// Gives the pins that the board declaration states for each peripheral, as the build tool gives
/// them (SPH-BLD-037).
fn peripheral_pins() -> Vec<(String, BoardPin)> {
    let mut pins = Vec::new();
    let mut entry: Vec<&str> = Vec::new();
    let mut inside = false;
    for line in BOARD.lines().chain(["[[end]]"]) {
        if !line.starts_with("[[") {
            entry.push(line);
            continue;
        }
        if inside {
            pins.push(pin_of(&entry));
        }
        inside = line == "[[peripheral_pin]]";
        entry.clear();
    }
    pins
}

/// @relation(SPH-CHIP-H7-022, SPH-PORT-070, scope=function, role=Verifies)
#[test]
fn the_chip_layer_accepts_the_pins_of_each_peripheral_of_the_declaration() {
    let pins = peripheral_pins();
    for (name, peripheral) in TASK_PERIPHERALS {
        let own: Vec<BoardPin> = pins
            .iter()
            .filter(|(owner, _)| owner == name)
            .map(|(_, pin)| *pin)
            .collect();
        let placed = with_pins(peripheral, Vec::leak(own.clone()));
        assert!(placed.is_some(), "{name}: {own:?}");
    }
    assert!(
        task_peripheral("usart3").is_some(),
        "the declaration covers USART3"
    );
}

/// @relation(SPH-CHIP-H7-002, SPH-PORT-059, scope=function, role=Verifies)
#[test]
fn the_controlled_pins_of_the_declaration_are_the_actuator_and_arming_pins() {
    let pins: Vec<(u8, u32, bool)> = controlled_pins()
        .iter()
        .map(|pin| (pin.pin.port, pin.pin.number, pin.high))
        .collect();
    let gpioe = 4;
    let gpioj = 9;
    assert_eq!(
        pins,
        [
            (gpioe, 9, false),
            (gpioe, 11, false),
            (gpioj, 9, false),
            (gpioe, 14, false),
            (gpioe, 5, false)
        ]
    );
}

/// The peripherals that only the STM32H753 has: the cryptographic accelerator and the hash
/// processor (RM0433, memory map).
const H753_ONLY: [(&str, &str); 2] = [("CRYP", "0x4802_1000"), ("HASH", "0x4802_1400")];

/// @relation(SPH-CHIP-H7-001, SPH-PORT-058, scope=function, role=Verifies)
#[test]
fn the_chip_layer_uses_no_peripheral_of_one_variant_only() {
    let source = include_str!("../src/target.rs");
    for (name, base) in H753_ONLY {
        assert!(
            !source.contains(base),
            "the chip layer uses {name} at {base}"
        );
        assert!(!source.contains(name), "the chip layer names {name}");
    }
}

/// @relation(SPH-CHIP-H7-002, SPH-CHIP-H7-010, SPH-PORT-059, scope=function, role=Verifies)
#[test]
fn no_peripheral_pin_is_an_actuator_output() {
    for (name, alternate) in peripheral_pins() {
        assert!(
            !controlled_pins().iter().any(|pin| pin.pin == alternate.pin),
            "{:?} of {name} is an actuator output",
            alternate.pin
        );
    }
}

/// The shared register blocks: the clock and reset control, the external interrupt control and the
/// pin selection. Only the chip layer writes them (SPH-SUP-010); no task owns one.
const SHARED_BLOCKS: [(&str, &str); 3] = [
    ("RCC", "0x5802_4400"),
    ("EXTI", "0x5800_0000"),
    ("SYSCFG", "0x5800_0400"),
];

/// @relation(SPH-SUP-010, scope=function, role=Verifies)
#[test]
fn no_task_can_own_a_shared_register_block() {
    for (name, base) in SHARED_BLOCKS {
        let base = u32::from_str_radix(&base[2..].replace('_', ""), 16).expect("an address");
        let declared = BOARD.lines().any(|line| {
            line.strip_prefix("base = 0x")
                .and_then(|value| u32::from_str_radix(value, 16).ok())
                == Some(base)
        });
        assert!(!declared, "{name} is a peripheral that a task can own");
    }
}

/// @relation(SPH-CHIP-H7-012, SPH-PORT-062, scope=function, role=Verifies)
#[test]
fn the_chip_layer_claims_no_dma_isolation() {
    // The STM32H7x3 has no bus-level access controller. The claim is a constant, so the compiler
    // checks it.
    const _: () = assert!(!hs_sophron_chip_stm32h7x3::DMA_ISOLATION);
}
