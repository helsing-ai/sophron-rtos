// @relation(SPH-PORT-096, SPH-PORT-098, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The register areas of the STM32H7x3, and the constructor of each register of the chip layer
//! (SPH-PORT-096). The compiler checks each register against the areas when the chip layer builds.

use hs_sophron_register::{Register, RegisterAreas};

/// The register areas of the STM32H7x3.
pub(crate) struct Areas;

// SAFETY: each area holds registers or read-only system memory, and no Rust allocation:
// - 0x4000_0000 to 0x5FFF_FFFF is the peripheral area, which RM0433 table 7 maps as device memory;
// - 0x1FF0_9800 to 0x1FF0_9807 holds the stack pointer and the reset vector of the ROM bootloader in
//   the system memory (RM0433 table 7, AN2606), which the chip layer only reads;
// - 0x1FF1_E800 to 0x1FF1_E80B is the unique device ID register (RM0433 section 61.1), which the
//   chip layer only reads;
// - 0x2000_0000 to 0x2000_0003 is the request word in DTCM. Each board of the chip places its kernel
//   data above 0x2001_0000, so the word is outside each Rust allocation (SPH-CHIP-H7-009).
#[allow(unsafe_code)]
unsafe impl RegisterAreas for Areas {
    const AREAS: &'static [core::ops::Range<usize>] = &[
        0x4000_0000..0x6000_0000,
        0x1FF0_9800..0x1FF0_9808,
        0x1FF1_E800..0x1FF1_E80C,
        0x2000_0000..0x2000_0004,
    ];
}

/// The base of the reset and clock control (RM0433 table 8).
pub(crate) const RCC: usize = 0x5802_4400;

/// Gives the word register at `BASE + OFFSET` (SPH-PORT-096).
pub(crate) const fn reg<const BASE: usize, const OFFSET: usize>() -> Register<u32> {
    Register::new::<Areas, BASE, OFFSET>()
}
