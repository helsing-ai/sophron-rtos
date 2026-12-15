// @relation(SPH-CHIP-AN524-003, SPH-STK-010, SPH-STK-014, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The unprivileged access of the peripheral protection controllers (SPH-CHIP-AN524-003).
//!
//! A peripheral protection controller of the SSE-200 subsystem refuses each unprivileged access to a
//! port whose access bit is clear. The chip layer sets the bit of each port that a device region of
//! the image table lies inside, and no other bit. The memory protection unit then decides which task
//! reaches the peripheral.

use hs_sophron_table::{REGION_DEVICE, RegionEntry};

/// The binary logarithm of the size of the address frame of one port, 4 KiB.
const PORT_SHIFT: u32 = 12;
/// Bit 28 selects the Secure alias of a peripheral: 0x5xxxxxxx is the Secure alias of 0x4xxxxxxx.
const SECURE_ALIAS: u32 = 1 << 28;

/// One expansion APB controller of mps3-an524: its first port address and its number of ports.
struct Expansion {
    first: u32,
    ports: u32,
}

/// The expansion APB controller 2 of mps3-an524: the SCC, the I2S audio, the FPGA I/O, UART0 to
/// UART5, a reserved port, the CLCD and the RTC, in frames of 4 KiB from 0x41300000.
const APB_EXP2: Expansion = Expansion {
    first: 0x4130_0000,
    ports: 12,
};

/// The access bits of the controllers that tasks use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PpcAccess {
    /// The Secure unprivileged access bits of the expansion APB controller 2.
    pub apb_exp2: u32,
}

impl PpcAccess {
    /// No unprivileged access.
    pub const NONE: PpcAccess = PpcAccess { apb_exp2: 0 };
}

/// Gives the port of `expansion` whose frame holds the whole region, or `None`. The region may be at
/// the Non-secure address or at the Secure alias of the port. The ports are 4 KiB frames, so the
/// port is the offset divided by 4096 and its frame ends at the next multiple.
fn port_of(expansion: &Expansion, region: &RegionEntry) -> Option<u32> {
    let base = region.base & !SECURE_ALIAS;
    let Some(offset) = base.checked_sub(expansion.first) else {
        return None;
    };
    let port = offset >> PORT_SHIFT;
    let frame_end = u64::from(port).saturating_add(1) << PORT_SHIFT;
    let region_end = u64::from(offset).saturating_add(u64::from(region.size));
    let inside = port < expansion.ports && region.size > 0 && region_end <= frame_end;
    if !inside {
        return None;
    }
    Some(port)
}

/// Gives the unprivileged access bits for the device regions of the image table.
pub fn ppc_access(regions: &[RegionEntry]) -> PpcAccess {
    let mut access = PpcAccess::NONE;
    for region in regions {
        if region.attributes & REGION_DEVICE == 0 {
            continue;
        }
        let Some(port) = port_of(&APB_EXP2, region) else {
            continue;
        };
        access.apb_exp2 |= 1u32.checked_shl(port).unwrap_or(0);
    }
    access
}
