// @relation(BOARD-FRDM-S32K3-001, BOARD-FRDM-S32K3-002, BOARD-FRDM-S32K3-003, BOARD-FRDM-S32K3-004, BOARD-FRDM-S32K3-006, BOARD-FRDM-S32K3-007, BOARD-FRDM-S32K3-008, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the board declaration of the FRDM-A-S32K358 against its requirements and the S32K3 chip
//! layer.
#![allow(
    clippy::expect_used,
    missing_docs,
    reason = "test code panics to report a failure"
)]

use hs_sophron_build::{Catalogue, parse_board};
use hs_sophron_chip_s32k3::{
    DTCM_END, DTCM_START, DTCM_WRITE_BYTES, controlled_pin, image_header, master_domain,
    rmii_divider, task_peripheral, with_link, with_pins,
};
use std::path::Path;

const BOARD: &str = include_str!("../../../boards/frdm-s32k3/frdm-a-s32k358.toml");

fn board() -> hs_sophron_build::Board {
    parse_board(BOARD, "frdm-s32k3").expect("the declaration parses")
}

/// @relation(BOARD-FRDM-S32K3-006, scope=function, role=Verifies)
#[test]
fn the_gmac_is_eth_with_its_block_interrupt_and_bus_master() {
    let eth = board().peripheral("eth").cloned().expect("eth");
    assert_eq!(
        (eth.base, eth.size, eth.irq),
        (0x4048_4000, 0x2000, Some(224))
    );
    assert_eq!(eth.bus_master.as_deref(), Some("own"));
    assert!(
        board().pins_of("eth").is_empty(),
        "the chip layer holds the pins"
    );
    let peripheral = task_peripheral("eth").expect("the chip layer serves eth");
    assert!(with_pins(peripheral, &[]).is_some());
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../boards");
    let catalogue = Catalogue::load(&root, "frdm-s32k3", &[String::from("frdm-a-s32k358")])
        .expect("the family and the board load");
    assert!(catalogue.family.dma_masters.contains(&String::from("eth")));
    assert!(
        !catalogue
            .family
            .dma_masters
            .contains(&String::from("gmac0"))
    );
    for master in &catalogue.family.dma_masters {
        assert!(master_domain(master).is_some(), "{master}");
    }
}

/// @relation(BOARD-FRDM-S32K3-007, scope=function, role=Verifies)
#[test]
fn the_phy_is_a_ksz8091_at_mdio_address_0_with_its_clock_on_ptc19() {
    assert!(BOARD.contains("KSZ8091RNDIA at MDIO address 0"));
    assert!(BOARD.contains("in RMII 50 MHz clock mode"));
    assert!(BOARD.contains("drives PTC19"));
}

/// @relation(BOARD-FRDM-S32K3-008, scope=function, role=Verifies)
#[test]
fn the_link_is_100_mbit_s_full_duplex_and_the_chip_layer_serves_it() {
    let eth = board().peripheral("eth").cloned().expect("eth");
    let link = eth.link().expect("a link");
    assert_eq!((link.speed_mbps, link.full_duplex), (100, true));
    let peripheral = task_peripheral("eth").expect("eth");
    let linked = with_link(peripheral, Some((link.speed_mbps, link.full_duplex))).expect("served");
    assert_eq!(linked.rmii_divider, rmii_divider(100));
}

fn catalogue() -> Catalogue {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../boards");
    Catalogue::load(&root, "frdm-s32k3", &[String::from("frdm-a-s32k358")])
        .expect("the family and the board load")
}

/// @relation(BOARD-FRDM-S32K3-001, scope=function, role=Verifies)
#[test]
fn the_images_start_at_the_program_flash_and_the_data_is_in_dtcm_and_sram() {
    let board = board();
    assert!(board.boot_block_first, "the image header is at the base");
    assert_eq!(board.kernel_code.base, 0x0040_0000);
    assert_eq!(
        (board.kernel_data.base, board.kernel_data.size),
        (0x2000_0000, 0x2_0000),
        "the kernel data fills the DTCM"
    );
    let family = catalogue().family;
    let kernel_end = board.kernel_code.base + board.kernel_code.size;
    assert!(
        family.task_code.base >= kernel_end,
        "the task code is above the kernel"
    );
    assert!(
        family.task_code.base + family.task_code.size <= 0x00BD_4000,
        "the task code is below the area of the security engine"
    );
    assert_eq!(
        family.task_data.base, 0x2040_0000,
        "the task data is in the SRAM"
    );
}

/// @relation(BOARD-FRDM-S32K3-002, scope=function, role=Verifies)
#[test]
fn the_oscillator_is_a_16_mhz_crystal_and_lpuart6_is_declared_with_its_pins() {
    let oscillator = board().oscillator.expect("an oscillator");
    assert_eq!(
        (oscillator.frequency_hz, oscillator.mode.as_str()),
        (16_000_000, "crystal")
    );
    let uart = board().peripheral("lpuart6").cloned().expect("lpuart6");
    assert_eq!(uart.base, 0x4034_0000);
    let peripheral = task_peripheral("lpuart6").expect("the chip layer serves lpuart6");
    let pins: Vec<u32> = peripheral.pins.iter().map(|pin| pin.pin).collect();
    assert_eq!(pins, [16, 15], "TX on PTA16, RX on PTA15");
    assert!(BOARD.contains("RX on PTA15, TX on PTA16"));
}

/// @relation(BOARD-FRDM-S32K3-003, scope=function, role=Verifies)
#[test]
fn the_controlled_pins_are_the_outputs_of_both_rgb_leds_each_low() {
    let pins: Vec<(String, u8, String)> = board()
        .controlled_pins
        .iter()
        .map(|pin| (pin.port.clone(), pin.pin, pin.level.clone()))
        .collect();
    let expected: Vec<(String, u8, String)> = [
        ("ptg", 29),
        ("ptg", 30),
        ("ptg", 31),
        ("ptf", 21),
        ("ptf", 22),
        ("ptf", 23),
    ]
    .iter()
    .map(|(port, pin)| (String::from(*port), *pin, String::from("low")))
    .collect();
    assert_eq!(pins, expected);
    for pin in &board().controlled_pins {
        assert!(
            controlled_pin(&pin.port, u32::from(pin.pin), &pin.level, &pin.pull).is_some(),
            "the chip layer serves {}",
            pin.name
        );
    }
}

/// @relation(BOARD-FRDM-S32K3-004, scope=function, role=Verifies)
#[test]
fn the_image_header_names_no_lifecycle_configuration() {
    let header = image_header(0x0040_0100_u32);
    assert_eq!(
        header.tail[5], 0xFFFF_FFFF,
        "the word at offset 0x24 names no lifecycle configuration"
    );
}

/// The memory preparation of the chip layer writes the whole DTCM that the board declares, which
/// holds the kernel data and the stack of the reset handler, with one 32-bit write for each word.
/// @relation(SPH-CHIP-S32K3-023, scope=function, role=Verifies)
#[test]
fn the_memory_preparation_writes_the_whole_dtcm_with_word_writes() {
    let board = board();
    let dtcm = board
        .memory
        .iter()
        .find(|memory| memory.name == "dtcm")
        .expect("the board declares the DTCM");
    assert_eq!(
        (DTCM_START, DTCM_END - DTCM_START),
        (dtcm.base, dtcm.size),
        "the preparation covers the declared DTCM"
    );
    assert_eq!(
        (dtcm.base, dtcm.size),
        (board.kernel_data.base, board.kernel_data.size),
        "the kernel data and the main stack are in the prepared memory"
    );
    assert_eq!(DTCM_WRITE_BYTES, 4, "each write is one whole word");
    assert_eq!(
        DTCM_START % DTCM_WRITE_BYTES,
        0,
        "the first write is aligned"
    );
    assert_eq!(
        (DTCM_END - DTCM_START) % DTCM_WRITE_BYTES,
        0,
        "the last write ends at the end of the DTCM"
    );
}

/// @relation(SPH-BLD-056, scope=function, role=Verifies)
#[test]
fn the_family_groups_the_bus_masters_of_each_shared_xrdc_domain() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../boards");
    let catalogue = Catalogue::load(&root, "frdm-s32k3", &[String::from("frdm-a-s32k358")])
        .expect("the family and the board load");
    let family = &catalogue.family;
    for (index, first) in family.dma_masters.iter().enumerate() {
        for second in family.dma_masters.iter().skip(index + 1) {
            let shared = master_domain(first) == master_domain(second);
            let grouped = family
                .dma_domains
                .iter()
                .any(|domain| domain.masters.contains(first) && domain.masters.contains(second));
            assert_eq!(
                grouped, shared,
                "`{first}` and `{second}`: the family group agrees with the chip layer"
            );
        }
    }
}
