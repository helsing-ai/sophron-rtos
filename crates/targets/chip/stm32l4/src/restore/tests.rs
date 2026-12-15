// @relation(SPH-CHIP-L4-022, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

/// The state that the chip layer records at boot: each field of each pin set.
const SAVED: PortState = PortState {
    moder: 0xFFFF_FFFF,
    otyper: 0xFFFF,
    ospeedr: 0xFFFF_FFFF,
    pupdr: 0xFFFF_FFFF,
    odr: 0xFFFF,
    afrl: 0xFFFF_FFFF,
    afrh: 0xFFFF_FFFF,
};

/// The state at the restart: each field of each pin clear.
const CURRENT: PortState = PortState {
    moder: 0,
    otyper: 0,
    ospeedr: 0,
    pupdr: 0,
    odr: 0,
    afrl: 0,
    afrh: 0,
};

/// The owner holds PA8 and PA15; PA9 to PA12 are the pins of USART1 and CAN1 of other tasks. A
/// restore writes the fields of the held pins only (SPH-CHIP-L4-022).
/// @relation(SPH-CHIP-L4-022, scope=function, role=Verifies)
#[test]
fn a_restore_writes_the_fields_of_the_held_pins_only() {
    let held = (1 << 8) | (1 << 15);
    let restored = restored(&SAVED, &CURRENT, held);
    assert_eq!(restored.moder, (0b11 << 16) | (0b11 << 30));
    assert_eq!(restored.otyper, (1 << 8) | (1 << 15));
    assert_eq!(restored.pupdr, (0b11 << 16) | (0b11 << 30));
    assert_eq!(restored.afrl, 0);
    assert_eq!(restored.afrh, 0xF | (0xF << 28));
    assert_eq!(restored.odr, CURRENT.odr, "the level goes through BSRR");
}

/// A restore keeps each field of a pin that the owner does not hold (SPH-CHIP-L4-022).
/// @relation(SPH-CHIP-L4-022, scope=function, role=Verifies)
#[test]
fn a_restore_keeps_each_field_of_a_pin_of_another_task() {
    let held = (1 << 8) | (1 << 15);
    let restored = restored(&CURRENT, &SAVED, held);
    assert_eq!(restored.moder, !((0b11 << 16) | (0b11 << 30)));
    assert_eq!(restored.otyper, 0xFFFF & !((1 << 8) | (1 << 15)));
    assert_eq!(restored.afrh, !(0xF | (0xF << 28)));
}

/// The level word sets and clears the held pins only (SPH-CHIP-L4-022).
/// @relation(SPH-CHIP-L4-022, scope=function, role=Verifies)
#[test]
fn the_level_word_sets_and_clears_the_held_pins_only() {
    let held = (1 << 8) | (1 << 15);
    assert_eq!(level_word(1 << 8, held), (1 << 8) | (1 << (15 + 16)));
    assert_eq!(level_word(0xFFFF, held), (1 << 8) | (1 << 15));
    assert_eq!(level_word(0, 0), 0, "no held pin, no change");
}
