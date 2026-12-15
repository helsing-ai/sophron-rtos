// @relation(SPH-CHIP-U5-003, SPH-PORT-096, SPH-PORT-098, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The register areas of the STM32U5, and the constructor of each register of the chip layer
//! (SPH-PORT-096). The compiler checks each register against the areas when the chip layer builds.
//! Each peripheral is reached through its Secure alias, where bit 28 of the address is set
//! (SPH-CHIP-U5-003).

use hs_sophron_register::{Register, RegisterAreas};

/// The register areas of the STM32U5.
pub(crate) struct Areas;

// SAFETY: each area holds registers or read-only factory data, and no Rust allocation:
// - 0x5000_0000 to 0x5FFF_FFFF is the Secure alias of the peripheral area, which RM0456 table 6
//   maps as device memory;
// - 0x0BFA_0700 to 0x0BFA_070B is the unique device ID register (RM0456 section 76.1), which the
//   chip layer only reads;
// - 0x0BFA_07A0 to 0x0BFA_07A3 is the word that holds the flash size data register (RM0456
//   section 76.2) in its low half, in the read-only system flash, which the chip layer only reads;
// - 0xE004_4000 to 0xE004_4003 is DBGMCU_IDCODE (RM0456 section 75.12.4), which the chip layer only
//   reads.
#[allow(unsafe_code)]
unsafe impl RegisterAreas for Areas {
    const AREAS: &'static [core::ops::Range<usize>] = &[
        0x5000_0000..0x6000_0000,
        0x0BFA_0700..0x0BFA_070C,
        0x0BFA_07A0..0x0BFA_07A4,
        0xE004_4000..0xE004_4004,
    ];
}

/// The Secure alias of the reset and clock control (RM0456 table 6).
pub(crate) const RCC: usize = 0x5602_0C00;

/// Gives the word register at `BASE + OFFSET` (SPH-PORT-096).
pub(crate) const fn reg<const BASE: usize, const OFFSET: usize>() -> Register<u32> {
    Register::new::<Areas, BASE, OFFSET>()
}
