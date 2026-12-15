// @relation(SPH-PORT-096, SPH-PORT-098, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The register areas of the S32K358, and the constructor of each register of the chip layer
//! (SPH-PORT-096). The compiler checks each register against the areas when the chip layer builds.

use hs_sophron_register::{Register, RegisterAreas};

/// The register areas of the S32K358.
pub(crate) struct Areas;

// SAFETY: each area holds registers or read-only memory, and no Rust allocation:
// - 0x4000_0000 to 0x405F_FFFF holds the peripheral bridges AIPS_0 to AIPS_2, which the S32K3
//   reference manual (section 3.7) maps as device memory;
// - 0x1B00_0040 to 0x1B00_0047 holds the UID in the UTEST area (table 202), which the chip layer only
//   reads.
#[allow(unsafe_code)]
unsafe impl RegisterAreas for Areas {
    const AREAS: &'static [core::ops::Range<usize>] =
        &[0x4000_0000..0x4060_0000, 0x1B00_0040..0x1B00_0048];
}

/// Gives the word register at `BASE + OFFSET` (SPH-PORT-096).
pub(crate) const fn reg<const BASE: usize, const OFFSET: usize>() -> Register<u32> {
    Register::new::<Areas, BASE, OFFSET>()
}
