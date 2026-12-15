// @relation(SPH-CHIP-RP2350-009, SPH-PORT-061, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The decisions of the safe state (SPH-CHIP-RP2350-009).

use crate::pins::Stop;

/// The value of the safe-state word after the safe state, for a debugger.
pub const SAFE_STATE_ENTERED: u32 = 0x5afe_5afe;

/// Gives the RESETS bits that the safe state sets: the bits of each peripheral that the board names.
pub const fn safe_state_resets(stops: &[Stop]) -> u32 {
    let mut bits = 0;
    let mut rest = stops;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one stop.
    while let Some((stop, tail)) = rest.split_first() {
        bits |= stop.reset;
        rest = tail;
    }
    bits
}
