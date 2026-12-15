// @relation(SPH-SHIM-072, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the peripheral areas that the chip layer permits a task to own (SPH-SHIM-072): each
//! peripheral of each board declaration of the chip lies in one, and a register block that only the
//! chip layer writes lies in none.
#![allow(
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_chip_rp2350::TASK_PERIPHERAL_AREAS;
use hs_sophron_shim_core::area_holds;
use hs_sophron_table::{REGION_DEVICE, REGION_READ, REGION_WRITE, RegionEntry};

/// The board declarations of the chip.
const BOARDS: [&str; 2] = [
    include_str!("../../../../../boards/rp2350-arm/rp2350-pizero.toml"),
    include_str!("../../../../../boards/rp2350-hybrid/rp2350-pizero.toml"),
];

fn device(base: u32, size: u32) -> RegionEntry {
    RegionEntry {
        base,
        size,
        attributes: REGION_READ | REGION_WRITE | REGION_DEVICE,
    }
}

fn permitted(region: &RegionEntry) -> bool {
    TASK_PERIPHERAL_AREAS
        .iter()
        .any(|area| area_holds(area, region))
}

/// Reads an integer value of a `key = value` line, in hexadecimal with a `0x` prefix or in decimal.
fn value_of(line: &str, key: &str) -> Option<u32> {
    let rest = line
        .trim()
        .strip_prefix(key)?
        .trim_start()
        .strip_prefix('=')?
        .trim();
    let digits = rest.split_whitespace().next()?;
    match digits.strip_prefix("0x") {
        Some(hex) => u32::from_str_radix(&hex.replace('_', ""), 16).ok(),
        None => digits.parse().ok(),
    }
}

/// Gives the base and the size of each `[[peripheral]]` table of a board declaration.
fn peripherals_of(board: &str) -> Vec<(u32, u32)> {
    let mut found = Vec::new();
    let mut inside = false;
    let mut base = None;
    for line in board.lines() {
        let header = line.trim_start().starts_with('[');
        if header {
            inside = line.trim() == "[[peripheral]]";
            base = None;
            continue;
        }
        if !inside {
            continue;
        }
        if let Some(value) = value_of(line, "base") {
            base = Some(value);
        }
        if let (Some(size), Some(at)) = (value_of(line, "size"), base) {
            found.push((at, size));
        }
    }
    found
}

/// Each peripheral of each board declaration of the chip lies in a peripheral area, so each
/// demonstration system boots.
/// @relation(SPH-SHIM-072, scope=function, role=Verifies)
#[test]
fn each_peripheral_of_each_board_lies_in_a_permitted_area() {
    for board in BOARDS {
        let peripherals = peripherals_of(board);
        assert!(!peripherals.is_empty(), "the board declares a peripheral");
        for (base, size) in peripherals {
            assert!(
                permitted(&device(base, size)),
                "the peripheral at 0x{base:08x}, 0x{size:x} bytes"
            );
        }
    }
}

/// A register block that only the chip layer writes lies in no peripheral area.
/// @relation(SPH-SHIM-072, scope=function, role=Verifies)
#[test]
fn a_register_block_of_the_chip_layer_lies_in_no_permitted_area() {
    for (name, base, size) in [
        ("ACCESSCTRL", 0x4006_0000, 0x8000),
        ("RESETS", 0x4002_0000, 0x8000),
        (
            "IO_BANK0 past the GPIO control registers",
            0x4002_8000,
            0x8000,
        ),
        ("PADS_BANK0", 0x4003_8000, 0x8000),
    ] {
        assert!(!permitted(&device(base, size)), "{name}");
    }
}

/// No two peripheral areas overlap, and no area passes the end of the address space.
/// @relation(SPH-SHIM-072, scope=function, role=Verifies)
#[test]
fn the_peripheral_areas_are_disjoint() {
    for (index, area) in TASK_PERIPHERAL_AREAS.iter().enumerate() {
        let end = u64::from(area.base) + u64::from(area.size);
        assert!(end <= 1 << 32, "area {index}");
        for other in TASK_PERIPHERAL_AREAS.iter().skip(index + 1) {
            let other_end = u64::from(other.base) + u64::from(other.size);
            let disjoint = end <= u64::from(other.base) || other_end <= u64::from(area.base);
            assert!(
                disjoint,
                "area 0x{:08x} and area 0x{:08x}",
                area.base, other.base
            );
        }
    }
}
