// @relation(SPH-CHIP-U5-004, SPH-CHIP-U5-005, SPH-CHIP-U5-006, SPH-CHIP-U5-011, SPH-CHIP-U5-022, SPH-PORT-059, SPH-PORT-060, SPH-CHIP-U5-028, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    reason = "test arithmetic"
)]
use super::*;

/// One step of the reset handler, as the recording steps see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Pins,
    Vectors,
    Identity,
    SleepClocks,
    Clocks,
    Icache,
    SafeState,
}

/// Steps that record their order, with the result of the identity check, of the clock setting and of
/// the ICACHE invalidation.
struct Recording {
    identity: bool,
    clocks_ready: bool,
    icache_ready: bool,
    steps: Vec<Step>,
}

impl ResetSteps for Recording {
    fn pins_inactive(&mut self) {
        self.steps.push(Step::Pins);
    }
    fn use_kernel_vectors(&mut self) {
        self.steps.push(Step::Vectors);
    }
    fn identity_holds(&mut self) -> bool {
        self.steps.push(Step::Identity);
        self.identity
    }
    fn enter_safe_state(&mut self) {
        self.steps.push(Step::SafeState);
    }
    fn restore_sleep_clocks(&mut self) {
        self.steps.push(Step::SleepClocks);
    }
    fn configure_clocks(&mut self) -> bool {
        self.steps.push(Step::Clocks);
        self.clocks_ready
    }
    fn enable_icache(&mut self) -> bool {
        self.steps.push(Step::Icache);
        self.icache_ready
    }
}

/// Gives the steps of one reset with the results of the identity check, the clock setting and the
/// ICACHE invalidation.
fn steps_with(identity: bool, clocks_ready: bool, icache_ready: bool) -> Vec<Step> {
    let mut recording = Recording {
        identity,
        clocks_ready,
        icache_ready,
        steps: Vec::new(),
    };
    reset_sequence(&mut recording);
    recording.steps
}

/// Gives the steps of one reset whose clocks and ICACHE become ready.
fn steps_of(identity: bool) -> Vec<Step> {
    steps_with(identity, true, true)
}

/// The controlled pins come first, the vector table before each clock, and the ICACHE after the
/// clocks (SPH-CHIP-U5-004, SPH-CHIP-U5-005, SPH-CHIP-U5-006, SPH-CHIP-U5-011).
/// @relation(SPH-CHIP-U5-004, SPH-CHIP-U5-005, SPH-CHIP-U5-006, SPH-CHIP-U5-011, SPH-CHIP-U5-028, SPH-PORT-059, SPH-PORT-060, scope=function, role=Verifies)
#[test]
fn the_pins_come_first_and_the_vectors_before_the_clocks() {
    assert_eq!(
        steps_of(true),
        [
            Step::Pins,
            Step::Vectors,
            Step::Identity,
            Step::SleepClocks,
            Step::Clocks,
            Step::Icache
        ]
    );
}

/// Another chip gives the safe state before a clock register is written (SPH-CHIP-U5-022).
/// @relation(SPH-CHIP-U5-022, scope=function, role=Verifies)
#[test]
fn another_chip_enters_the_safe_state_before_the_clocks() {
    assert_eq!(
        steps_of(false),
        [Step::Pins, Step::Vectors, Step::Identity, Step::SafeState]
    );
}

/// A clock setting whose ready flag does not come within its bound gives the safe state, and the
/// ICACHE is not enabled (SPH-CHIP-U5-006).
/// @relation(SPH-CHIP-U5-006, scope=function, role=Verifies)
#[test]
fn a_clock_that_does_not_become_ready_enters_the_safe_state() {
    assert_eq!(
        steps_with(true, false, true),
        [
            Step::Pins,
            Step::Vectors,
            Step::Identity,
            Step::SleepClocks,
            Step::Clocks,
            Step::SafeState
        ]
    );
}

/// An ICACHE invalidation that does not end within its bound gives the safe state
/// (SPH-CHIP-U5-011).
/// @relation(SPH-CHIP-U5-011, scope=function, role=Verifies)
#[test]
fn an_icache_invalidation_that_does_not_end_enters_the_safe_state() {
    assert_eq!(
        steps_with(true, true, false),
        [
            Step::Pins,
            Step::Vectors,
            Step::Identity,
            Step::SleepClocks,
            Step::Clocks,
            Step::Icache,
            Step::SafeState
        ]
    );
}

/// The bound of each wait of the reset handler is 400 000 reads. One read takes at least one cycle of
/// the processor clock, so the bound is at least 2.5 ms, which is more than each time that DS13086
/// gives: 76 µs for the regulator from range 4 to range 1 (table 76), 50 µs for the lock of PLL1
/// (table 87) and 3.6 µs for the start of HSI16 (table 82) (SPH-CHIP-U5-006, SPH-CHIP-U5-011).
/// @relation(SPH-CHIP-U5-006, SPH-CHIP-U5-011, scope=function, role=Verifies)
#[test]
fn the_ready_bound_is_longer_than_each_ready_time_of_the_data_sheet() {
    assert_eq!(READY_POLLS, 400_000);
    let cycles_per_us = u64::from(crate::clocks::PROCESSOR_HZ) / 1_000_000;
    let bound_us = u64::from(READY_POLLS) / cycles_per_us;
    assert_eq!(bound_us, 2_500);
    for (ready_us, what) in [(76, "VOSRDY"), (50, "PLL1RDY"), (4, "HSIRDY")] {
        assert!(bound_us > ready_us * 10, "the bound of {what}");
    }
}

/// The Sleep and Stop clock registers are the eight registers of RM0456, sections 11.8.37 to 11.8.44,
/// at their offsets, and each gets its reset value 0xFFFFFFFF. The offset 0x0C0 between
/// RCC_AHB3SMENR and RCC_APB1SMENR1 is reserved (SPH-CHIP-U5-028).
/// @relation(SPH-CHIP-U5-028, scope=function, role=Verifies)
#[test]
fn the_sleep_clocks_are_the_eight_registers_with_their_reset_value() {
    assert_eq!(
        SLEEP_CLOCK_OFFSETS,
        [0x0B0, 0x0B4, 0x0B8, 0x0BC, 0x0C4, 0x0C8, 0x0CC, 0x0D0]
    );
    assert!(!SLEEP_CLOCK_OFFSETS.contains(&0x0C0), "a reserved offset");
    assert_eq!(SLEEP_CLOCKS_RESET, 0xFFFF_FFFF);
}
