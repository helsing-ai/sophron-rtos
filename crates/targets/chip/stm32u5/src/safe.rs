// @relation(SPH-CHIP-U5-020, SPH-PORT-061, SPH-PORT-071, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The decision of the safe state: each build halts, and no build starts the system bootloader or
//! the RSS (SPH-CHIP-U5-020). The on-board debug probe reads the halted state (SPH-PORT-071).

/// False: the chip layer does not start the system bootloader, so a board cannot state it as the end
/// of the safe state of a debug build (SPH-CHIP-U5-020, SPH-BLD-038).
pub const STARTS_ROM_BOOTLOADER: bool = false;

#[cfg(test)]
mod tests;
