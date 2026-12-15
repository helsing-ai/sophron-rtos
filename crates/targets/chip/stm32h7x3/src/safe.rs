// @relation(SPH-CHIP-H7-008, SPH-CHIP-H7-009, SPH-PORT-061, SPH-PORT-071, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The decision of the safe state: halt in a release build (SPH-CHIP-H7-008), and in a debug build
//! return to the ROM bootloader when the board states it, else halt (SPH-CHIP-H7-009, SPH-PORT-071).

/// The value of the request word that asks the next reset to start the ROM bootloader.
pub const DFU_REQUEST: u32 = 0xDF00_B007;

/// True: the chip layer can start the ROM bootloader of the chip, so a board can state it as the end
/// of the safe state of a debug build (SPH-BLD-038).
pub const STARTS_ROM_BOOTLOADER: bool = true;

/// What the safe state does after the controlled pins are inactive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SafeState {
    /// Stop the processor in a loop with interrupts disabled (SPH-CHIP-H7-008).
    Halt,
    /// Record the request, and reset into the ROM bootloader (SPH-CHIP-H7-009).
    ReturnToBootloader,
}

/// Gives the safe state of a build: `debug_build` is true when `debug_assertions` is on, and
/// `bootloader` is true when the board states the ROM bootloader as the end of the safe state of a
/// debug build.
pub const fn safe_state(debug_build: bool, bootloader: bool) -> SafeState {
    if debug_build && bootloader {
        return SafeState::ReturnToBootloader;
    }
    SafeState::Halt
}

/// Tells whether the reset handler starts the ROM bootloader: only in a debug build of a board that
/// states it, and only when the request word holds the request.
pub const fn starts_rom_bootloader(debug_build: bool, bootloader: bool, request: u32) -> bool {
    let requested = request == DFU_REQUEST;
    debug_build && bootloader && requested
}

#[cfg(test)]
mod tests;
