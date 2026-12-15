// @relation(SPH-CHIP-S32K3-023, SPH-CHIP-S32K3-030, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the bounds of the memory preparation against the board declaration: the preparation
//! writes each memory area `dtcm` and `itcm` of each board of the chip from its base to its end
//! (SPH-CHIP-S32K3-023, SPH-CHIP-S32K3-030).
#![allow(
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_chip_s32k3::{DTCM_END, DTCM_START, DTCM_WRITE_BYTES, ITCM_END, ITCM_START};

/// The board declarations of the chip.
const BOARDS: [&str; 1] = [include_str!(
    "../../../../../boards/frdm-s32k3/frdm-a-s32k358.toml"
)];

/// The width in bytes of each store to the ITCM: a store of two registers.
const ITCM_STORE_BYTES: u32 = 8;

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

/// Gives the base and the size of the `[[memory]]` table of a board declaration with the name.
fn memory_of(board: &str, name: &str) -> Option<(u32, u32)> {
    let wanted = format!("name = \"{name}\"");
    let mut inside = false;
    let mut named = false;
    let mut base = None;
    for line in board.lines() {
        if line.trim_start().starts_with('[') {
            inside = line.trim() == "[[memory]]";
            named = false;
            base = None;
            continue;
        }
        if !inside {
            continue;
        }
        named |= line.trim() == wanted;
        if let Some(value) = value_of(line, "base") {
            base = Some(value);
        }
        if let (true, Some(at), Some(size)) = (named, base, value_of(line, "size")) {
            return Some((at, size));
        }
    }
    None
}

/// The preparation writes the whole DTCM of each board, in whole words.
/// @relation(SPH-CHIP-S32K3-023, scope=function, role=Verifies)
#[test]
fn the_preparation_writes_the_whole_dtcm_of_each_board() {
    for board in BOARDS {
        let (base, size) = memory_of(board, "dtcm").expect("a board declares its DTCM");
        assert_eq!(DTCM_START, base, "the DTCM start");
        assert_eq!(DTCM_END, base + size, "the DTCM end");
        assert_eq!(size % DTCM_WRITE_BYTES, 0, "whole words");
    }
}

/// The preparation writes the whole ITCM of each board, in whole doublewords.
/// @relation(SPH-CHIP-S32K3-030, scope=function, role=Verifies)
#[test]
fn the_preparation_writes_the_whole_itcm_of_each_board() {
    for board in BOARDS {
        let (base, size) = memory_of(board, "itcm").expect("a board declares its ITCM");
        assert_eq!(ITCM_START, base, "the ITCM start");
        assert_eq!(ITCM_END, base + size, "the ITCM end");
        assert_eq!(base % ITCM_STORE_BYTES, 0, "an aligned start");
        assert_eq!(size % ITCM_STORE_BYTES, 0, "whole doublewords");
    }
}
