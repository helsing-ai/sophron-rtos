// @relation(SPH-PORT-096, SPH-PORT-098, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The register areas of the RP2350, and the constructor of each register of the chip layer
//! (SPH-PORT-096). The compiler checks each register against the areas when the chip layer builds.

use hs_sophron_register::{Register, RegisterAreas};

/// The register areas of the RP2350.
pub(crate) struct Areas;

// SAFETY: each area holds registers, and no Rust allocation (RP2350 datasheet, section 2.2):
// - 0x4000_0000 to 0x4FFF_FFFF is the APB segment of peripherals, with the atomic aliases of each
//   register at 0x1000, 0x2000 and 0x3000 above it;
// - 0xD000_0000 to 0xD000_0FFF is the SIO of the core that accesses it;
// - 0xD002_0000 to 0xD002_0FFF is the mirror of the Non-secure bank of the SIO.
#[allow(unsafe_code)]
unsafe impl RegisterAreas for Areas {
    const AREAS: &'static [core::ops::Range<usize>] = &[
        0x4000_0000..0x5000_0000,
        0xD000_0000..0xD000_1000,
        0xD002_0000..0xD002_1000,
    ];
}

/// Gives the word register at `BASE + OFFSET` (SPH-PORT-096).
pub(crate) const fn reg<const BASE: usize, const OFFSET: usize>() -> Register<u32> {
    Register::new::<Areas, BASE, OFFSET>()
}
