// @relation(SPH-CHIP-H7-014, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

/// The state that the chip layer records at reset: each field of each pin set.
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

/// @relation(SPH-CHIP-H7-014, scope=function, role=Verifies)
#[test]
fn a_restore_writes_the_fields_of_the_held_pins_only() {
    // The owner holds pins 3 and 15; pins 8 to 12 are the pins of a card controller of another task.
    let held = 1 << 3 | 1 << 15;
    let restored = restored(&SAVED, &CURRENT, held);
    assert_eq!(restored.moder, 0b11 << 6 | 0b11 << 30);
    assert_eq!(restored.otyper, 1 << 3 | 1 << 15);
    assert_eq!(restored.ospeedr, 0b11 << 6 | 0b11 << 30);
    assert_eq!(restored.pupdr, 0b11 << 6 | 0b11 << 30);
    assert_eq!(restored.afrl, 0xF << 12);
    assert_eq!(restored.afrh, 0xF << 28);
    assert_eq!(restored.odr, CURRENT.odr, "the level goes through BSRR");
}

/// @relation(SPH-CHIP-H7-014, scope=function, role=Verifies)
#[test]
fn a_restore_keeps_each_field_of_a_pin_that_the_owner_does_not_hold() {
    let held = 1 << 3 | 1 << 15;
    let restored = restored(&CURRENT, &SAVED, held);
    assert_eq!(restored.moder, !(0b11 << 6 | 0b11 << 30));
    assert_eq!(restored.otyper, 0xFFFF & !(1 << 3 | 1 << 15));
    assert_eq!(restored.afrl, !(0xF << 12));
    assert_eq!(restored.afrh, !(0xF << 28));
}

/// @relation(SPH-CHIP-H7-014, scope=function, role=Verifies)
#[test]
fn the_level_word_sets_and_clears_the_held_pins_only() {
    let held = 1 << 3 | 1 << 15;
    assert_eq!(level_word(1 << 3, held), 1 << 3 | 1 << (15 + 16));
    assert_eq!(level_word(0xFFFF, held), 1 << 3 | 1 << 15);
    assert_eq!(level_word(0, 0), 0, "no held pin, no change");
}
