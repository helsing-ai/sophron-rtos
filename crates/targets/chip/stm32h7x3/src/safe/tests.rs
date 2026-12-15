// @relation(SPH-CHIP-H7-008, SPH-CHIP-H7-009, SPH-PORT-061, SPH-PORT-071, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

/// @relation(SPH-CHIP-H7-008, SPH-PORT-061, scope=function, role=Verifies)
#[test]
fn a_release_build_halts() {
    assert_eq!(safe_state(false, false), SafeState::Halt);
    assert_eq!(safe_state(false, true), SafeState::Halt);
}

/// @relation(SPH-CHIP-H7-009, SPH-PORT-071, scope=function, role=Verifies)
#[test]
fn a_debug_build_returns_to_the_bootloader_only_when_the_board_states_it() {
    assert_eq!(safe_state(true, true), SafeState::ReturnToBootloader);
    assert_eq!(safe_state(true, false), SafeState::Halt);
}

/// @relation(SPH-CHIP-H7-008, SPH-CHIP-H7-009, SPH-PORT-061, SPH-PORT-071, scope=function, role=Verifies)
#[test]
fn only_a_debug_build_of_a_bootloader_board_with_the_request_starts_the_bootloader() {
    assert!(starts_rom_bootloader(true, true, DFU_REQUEST));
    assert!(!starts_rom_bootloader(true, false, DFU_REQUEST));
    assert!(!starts_rom_bootloader(true, true, 0));
    assert!(!starts_rom_bootloader(false, true, DFU_REQUEST));
    assert!(!starts_rom_bootloader(false, false, 0));
}

/// @relation(SPH-BLD-038, scope=function, role=Verifies)
#[test]
fn the_chip_layer_can_start_its_rom_bootloader() {
    const { assert!(STARTS_ROM_BOOTLOADER) };
}
