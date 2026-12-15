// @relation(SPH-CHIP-L4-003, SPH-CHIP-L4-004, SPH-CHIP-L4-010, SPH-CHIP-L4-036, SPH-CHIP-L4-021, SPH-CHIP-L4-023, SPH-CHIP-L4-026, SPH-CHIP-L4-030, SPH-CHIP-L4-034, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the board declarations of the chip against the chip layer: each parses with the build
//! tool, and the chip layer accepts each peripheral, pin, controlled pin, stop and oscillator.
#![allow(
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_build::{Board, Family, parse_board, parse_family};
use hs_sophron_chip_stm32l4::{
    BOOT_RECORDS, PllSource, READ_ONLY_AREAS, TASK_PERIPHERAL_AREAS, board_pin, controlled_pin,
    oscillator, overlaps_boot_records, pll_source, safe_state_stop, task_peripheral, with_pins,
};
use hs_sophron_shim_core::{Area, area_holds, areas_overlap};
use hs_sophron_table::{REGION_DEVICE, REGION_READ, REGION_WRITE, RegionEntry};

/// A family of the chip: its name, its declaration and the declarations of its boards.
type FamilyFiles = (&'static str, &'static str, &'static [&'static str]);

/// The families of the chip.
const FAMILIES: [FamilyFiles; 2] = [
    (
        "qemu-l4",
        include_str!("../../../../../boards/qemu-l4/qemu-l4.toml"),
        &[include_str!(
            "../../../../../boards/qemu-l4/qemu-b-l475e-iot01a.toml"
        )],
    ),
    (
        "nucleo-l4",
        include_str!("../../../../../boards/nucleo-l4/nucleo-l4.toml"),
        &[include_str!(
            "../../../../../boards/nucleo-l4/nucleo-l433rc-p.toml"
        )],
    ),
];

fn families() -> Vec<Family> {
    FAMILIES
        .iter()
        .map(|(_, text, _)| parse_family(text).expect("the family parses"))
        .collect()
}

fn boards() -> Vec<Board> {
    FAMILIES
        .iter()
        .flat_map(|(name, _, boards)| {
            boards
                .iter()
                .map(move |text| parse_board(text, name).expect("the board parses"))
        })
        .collect()
}

/// Each board names the chip layer, and states the 24 MHz crystal that it serves or no oscillator,
/// for which the PLL runs on the HSI16 (SPH-CHIP-L4-010, SPH-CHIP-L4-036).
/// @relation(SPH-CHIP-L4-010, SPH-CHIP-L4-036, scope=function, role=Verifies)
#[test]
fn each_board_states_an_oscillator_of_the_chip_layer() {
    for board in boards() {
        assert_eq!(board.chip, "stm32l4");
        let served = board
            .oscillator
            .as_ref()
            .map(|crystal| oscillator(crystal.frequency_hz, &crystal.mode).expect("served"));
        let expected = if served.is_some() {
            PllSource::Hse
        } else {
            PllSource::Hsi16
        };
        assert_eq!(pll_source(served), expected);
    }
}

/// No task area of a family holds a byte of the bootloader records (SPH-CHIP-L4-003).
/// @relation(SPH-CHIP-L4-003, scope=function, role=Verifies)
#[test]
fn no_task_area_of_a_family_holds_the_bootloader_records() {
    for family in families() {
        assert!(!overlaps_boot_records(
            family.task_data.base,
            family.task_data.size
        ));
        assert!(!overlaps_boot_records(
            family.task_code.base,
            family.task_code.size
        ));
    }
}

/// No memory area and no kernel area of a board holds a byte of the bootloader records, and only the
/// peripheral `boot_records` does (SPH-CHIP-L4-003, SPH-CHIP-L4-004).
/// @relation(SPH-CHIP-L4-003, SPH-CHIP-L4-004, scope=function, role=Verifies)
#[test]
fn only_the_boot_records_peripheral_holds_the_bootloader_records() {
    for board in boards() {
        for memory in &board.memory {
            assert!(
                !overlaps_boot_records(memory.base, memory.size),
                "{}",
                memory.name
            );
        }
        assert!(!overlaps_boot_records(
            board.kernel_data.base,
            board.kernel_data.size
        ));
        for peripheral in &board.peripherals {
            let held = overlaps_boot_records(peripheral.base, peripheral.size);
            assert_eq!(
                held,
                peripheral.name == "boot_records",
                "{}",
                peripheral.name
            );
        }
    }
    assert_eq!((BOOT_RECORDS.base, BOOT_RECORDS.size), (0x2000_0000, 0x100));
}

/// Each peripheral of each board lies in a task area of the chip layer, so that the shim core accepts
/// its device region, and the chip layer serves it (SPH-CHIP-L4-021, SPH-SHIM-072).
/// @relation(SPH-CHIP-L4-021, scope=function, role=Verifies)
#[test]
fn each_peripheral_lies_in_a_task_area() {
    for board in boards() {
        for peripheral in &board.peripherals {
            let region = RegionEntry {
                base: peripheral.base,
                size: peripheral.size,
                attributes: REGION_READ | REGION_WRITE | REGION_DEVICE,
            };
            let held = TASK_PERIPHERAL_AREAS
                .iter()
                .any(|area: &Area| area_holds(area, &region));
            assert!(held, "{}", peripheral.name);
            assert!(
                task_peripheral(&peripheral.name).is_some(),
                "{}",
                peripheral.name
            );
        }
    }
}

/// A board declares a peripheral read-only exactly when it lies in the factory data of the chip
/// layer (SPH-CHIP-L4-034, SPH-BLD-059).
/// @relation(SPH-CHIP-L4-034, scope=function, role=Verifies)
#[test]
fn a_peripheral_is_read_only_exactly_in_the_factory_data() {
    for board in boards() {
        for peripheral in &board.peripherals {
            let in_read_only = areas_overlap(&READ_ONLY_AREAS, peripheral.base, peripheral.size);
            assert_eq!(
                peripheral.is_read_only(),
                in_read_only,
                "{}",
                peripheral.name
            );
        }
    }
}

/// The chip layer accepts the pins that each board states for each of its peripherals, analog pins
/// of the ADC included (SPH-CHIP-L4-023, SPH-CHIP-L4-026).
/// @relation(SPH-CHIP-L4-023, SPH-CHIP-L4-026, scope=function, role=Verifies)
#[test]
fn the_chip_layer_accepts_the_pins_of_each_peripheral() {
    for board in boards() {
        for peripheral in &board.peripherals {
            let pins: Vec<_> = board
                .pins_of(&peripheral.name)
                .iter()
                .map(|pin| {
                    board_pin(
                        &pin.port,
                        u32::from(pin.pin),
                        u32::from(pin.function),
                        &pin.output,
                    )
                    .expect("a pin of the package")
                })
                .collect();
            let served = task_peripheral(&peripheral.name).expect("supported");
            if served.signals.is_empty() {
                assert!(pins.is_empty(), "{} has no pin", peripheral.name);
                continue;
            }
            assert!(
                with_pins(served, Vec::leak(pins)).is_some(),
                "{}",
                peripheral.name
            );
        }
    }
}

/// The chip layer accepts each controlled pin and each stop of the safe state of each board
/// (SPH-CHIP-L4-030, SPH-BLD-031).
/// @relation(SPH-CHIP-L4-030, scope=function, role=Verifies)
#[test]
fn the_chip_layer_accepts_the_controlled_pins_and_the_stops() {
    for board in boards() {
        for pin in &board.controlled_pins {
            assert!(
                controlled_pin(&pin.port, u32::from(pin.pin), &pin.level, &pin.pull).is_some(),
                "{}",
                pin.name
            );
        }
        for stop in &board.safe_state_stops {
            assert!(safe_state_stop(stop).is_some(), "{stop}");
        }
    }
}
