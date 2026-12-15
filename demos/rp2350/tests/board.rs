// @relation(BOARD-PIZERO-001, BOARD-PIZERO-002, BOARD-PIZERO-003, BOARD-PIZERO-004, BOARD-PIZERO-005, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the board declaration of the RP2350-PiZero against its requirements and the RP2350 chip
//! layer.
#![allow(
    clippy::expect_used,
    missing_docs,
    reason = "test code panics to report a failure"
)]

use hs_sophron_build::{Catalogue, parse_board};
use hs_sophron_chip_rp2350::{
    PAD_PDE, PAD_PUE, controlled_pin, oscillator, task_peripheral, with_vbus_detect,
};
use std::path::Path;

const BOARD: &str = include_str!("../../../boards/rp2350-arm/rp2350-pizero.toml");

fn board() -> hs_sophron_build::Board {
    parse_board(BOARD, "rp2350-arm").expect("the declaration parses")
}

fn catalogue() -> Catalogue {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../boards");
    Catalogue::load(&root, "rp2350-arm", &[String::from("rp2350-pizero")])
        .expect("the family and the board load")
}

/// @relation(BOARD-PIZERO-001, scope=function, role=Verifies)
#[test]
fn the_kernel_is_at_the_flash_base_with_the_boot_block_and_the_data_is_in_sram() {
    let board = board();
    assert_eq!(board.kernel_code.base, 0x1000_0000);
    assert_eq!(
        board.boot_area,
        Some(0x1000),
        "the boot block is in the first 4 KiB"
    );
    assert_eq!(
        board.kernel_data.base, 0x2000_0000,
        "core 0 starts at SRAM0"
    );
    let core1 = board.cores.first().expect("core 1");
    assert_eq!(
        core1.kernel_data_base, 0x2004_0000,
        "core 1 starts at SRAM4"
    );
    let family = catalogue().family;
    assert!(
        family.task_code.base >= board.kernel_code.base + board.kernel_code.size,
        "the task code is above the kernel image"
    );
    assert_eq!(
        family.task_data.base, 0x2001_0000,
        "the task data of core 0 is in SRAM0 to SRAM3"
    );
    let shared = family.shared_data.expect("shared data");
    assert_eq!(
        shared.base, 0x2008_0000,
        "the memory of both cores is SRAM8"
    );
}

/// @relation(BOARD-PIZERO-002, scope=function, role=Verifies)
#[test]
fn spi1_has_its_pins_and_the_card_select_is_gpio43_with_no_card_detect() {
    let board = board();
    let spi = board.peripheral("spi1").expect("spi1");
    assert_eq!(spi.base, 0x4008_8000);
    assert!(spi.card_detect_port.is_none() && spi.card_detect_pin.is_none());
    let chip = task_peripheral("spi1").expect("the chip layer serves spi1");
    let pins: Vec<u8> = chip.pins.iter().map(|pin| pin.pin).collect();
    assert_eq!(pins, [30, 31, 40], "SCK GPIO30, TX GPIO31, RX GPIO40");
    let window = board
        .peripheral("gpio40_43")
        .expect("the window of GPIO40 to GPIO43");
    assert_eq!(window.base, 0x4002_8140);
    assert_eq!(
        task_peripheral("gpio40_43").expect("served").window,
        Some(40),
        "the window holds GPIO43"
    );
}

/// @relation(BOARD-PIZERO-003, scope=function, role=Verifies)
#[test]
fn the_oscillator_is_a_12_mhz_crystal_and_the_safe_state_keeps_the_debug_port() {
    let board = board();
    let declared = board.oscillator.clone().expect("an oscillator");
    assert_eq!(
        (declared.frequency_hz, declared.mode.as_str()),
        (12_000_000, "crystal")
    );
    assert!(oscillator(declared.frequency_hz, &declared.mode).is_some());
    assert!(
        !board.debug_bootloader(),
        "a debug build halts and keeps SWD"
    );
}

/// @relation(BOARD-PIZERO-004, scope=function, role=Verifies)
#[test]
fn gpio22_is_a_controlled_pin_inactive_low_with_the_pull_down() {
    let pins = board().controlled_pins;
    assert_eq!(pins.len(), 1, "one controlled pin");
    let pin = &pins[0];
    assert_eq!(
        (
            pin.port.as_str(),
            pin.pin,
            pin.level.as_str(),
            pin.pull.as_str()
        ),
        ("gpio", 22, "low", "down")
    );
    let served =
        controlled_pin(&pin.port, u32::from(pin.pin), &pin.level, &pin.pull).expect("served");
    assert!(!served.high);
    assert!(served.pad & PAD_PDE != 0 && served.pad & PAD_PUE == 0);
}

/// @relation(BOARD-PIZERO-005, scope=function, role=Verifies)
#[test]
fn the_usb_controller_is_on_irq_14_and_vbus_reaches_no_detect_input() {
    let board = board();
    let usb = board.peripheral("usbctrl").expect("usbctrl");
    assert_eq!(
        (usb.base, usb.size, usb.irq),
        (0x5010_0000, 0x2_0000, Some(14))
    );
    assert_eq!(usb.vbus_sensing(), Some(false));
    let chip = task_peripheral("usbctrl").expect("served");
    let sensed =
        with_vbus_detect(chip, usb.vbus_sensing()).expect("the chip layer accepts the sensing");
    assert!(!sensed.vbus_detect);
}
