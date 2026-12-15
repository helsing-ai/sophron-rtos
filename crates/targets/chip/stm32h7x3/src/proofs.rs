// @relation(SPH-CHIP-H7-014, SPH-CHIP-H7-002, SPH-BLD-031, SPH-PORT-059, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Proof harnesses of the pin restore and of the controlled pins (HA-PANIC-EVIDENCE).

use crate::controlled::{controlled_pin, safe_state_stop};
use crate::restore::{PortState, level_word, restored};

/// Gives a port state with each register any value.
fn any_port() -> PortState {
    PortState {
        moder: kani::any(),
        otyper: kani::any(),
        ospeedr: kani::any(),
        pupdr: kani::any(),
        odr: kani::any(),
        afrl: kani::any(),
        afrh: kani::any(),
    }
}

/// Gives the bits of the field of `width` bits of pin `pin` in a register that holds the fields of
/// pins `first` to `first + 32 / width - 1`.
fn field(value: u32, pin: u32, width: u32, first: u32) -> u32 {
    let shift = (pin - first) * width;
    (value >> shift) & ((1 << width) - 1)
}

/// For any recorded state, current state and set of held pins, the restore takes each field of a
/// held pin from the recorded state and each field of another pin from the current state, and
/// keeps the output data register (SPH-CHIP-H7-014).
/// @relation(SPH-CHIP-H7-014, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(33)]
fn the_restore_writes_the_held_pins_and_keeps_the_others() {
    let saved = any_port();
    let current = any_port();
    let held: u16 = kani::any();
    let pin: u32 = kani::any();
    kani::assume(pin < 16);
    let state = restored(&saved, &current, held);
    let is_held = held >> pin & 1 != 0;
    kani::cover!(is_held, "a held pin");
    kani::cover!(!is_held, "a pin of another function");
    let source = if is_held { &saved } else { &current };
    assert_eq!(
        field(state.moder, pin, 2, 0),
        field(source.moder, pin, 2, 0)
    );
    assert_eq!(
        field(state.ospeedr, pin, 2, 0),
        field(source.ospeedr, pin, 2, 0)
    );
    assert_eq!(
        field(state.pupdr, pin, 2, 0),
        field(source.pupdr, pin, 2, 0)
    );
    assert_eq!(
        field(state.otyper, pin, 1, 0),
        field(source.otyper, pin, 1, 0)
    );
    if pin < 8 {
        assert_eq!(field(state.afrl, pin, 4, 0), field(source.afrl, pin, 4, 0));
    } else {
        assert_eq!(field(state.afrh, pin, 4, 8), field(source.afrh, pin, 4, 8));
    }
    assert_eq!(state.odr, current.odr);
    assert_eq!(
        state.otyper >> 16,
        current.otyper >> 16,
        "reserved bits stay"
    );
}

/// The set-reset word names only held pins, sets the pins whose recorded level is high and resets
/// the others (SPH-CHIP-H7-014).
/// @relation(SPH-CHIP-H7-014, scope=function, role=Verifies)
#[kani::proof]
fn the_level_word_changes_only_the_held_pins() {
    let odr: u32 = kani::any();
    let held: u16 = kani::any();
    let word = level_word(odr, held);
    let set = word & 0xFFFF;
    let reset = word >> 16;
    let held = u32::from(held);
    assert_eq!(set | reset, held, "each held pin, and no other");
    assert_eq!(set & reset, 0, "no pin both set and reset");
    assert_eq!(set, odr & held);
}

/// The decision of a controlled pin and of a safe-state stop never panics, and gives a pin only on
/// a port of the chip, GPIOA to GPIOK, with a number from 0 to 15 (SPH-BLD-031, SPH-CHIP-H7-002).
/// @relation(SPH-CHIP-H7-002, SPH-BLD-031, SPH-PORT-059, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(8)]
fn a_controlled_pin_is_a_pin_of_the_chip() {
    let names = ["gpioa", "gpioe", "gpiok", "gpiol", "spi1", ""];
    let levels = ["low", "high", "off"];
    let pulls = ["none", "up", "down", "sideways"];
    let port = names[kani::any::<usize>() % names.len()];
    let level = levels[kani::any::<usize>() % levels.len()];
    let pull = pulls[kani::any::<usize>() % pulls.len()];
    let number: u32 = kani::any();
    let decided = controlled_pin(port, number, level, pull);
    kani::cover!(decided.is_some(), "a supported pin");
    let Some(pin) = decided else {
        return;
    };
    assert!(pin.pin.number <= 15);
    assert!(usize::from(pin.pin.port) < crate::pins::PORT_COUNT);
    assert!(pin.pull <= 0b10);
    let _ = safe_state_stop(port);
}
