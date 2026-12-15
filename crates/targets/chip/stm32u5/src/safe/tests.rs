// @relation(SPH-CHIP-U5-020, SPH-PORT-071, SPH-BLD-038, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

/// The chip layer never starts the system bootloader, so the build of a board that states it as the
/// end of the debug safe state stops (SPH-BLD-038).
/// @relation(SPH-CHIP-U5-020, SPH-PORT-071, SPH-BLD-038, scope=function, role=Verifies)
#[test]
fn the_chip_layer_does_not_start_the_system_bootloader() {
    const { assert!(!STARTS_ROM_BOOTLOADER) };
}
