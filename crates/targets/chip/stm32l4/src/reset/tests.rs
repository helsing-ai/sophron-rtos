// @relation(SPH-CHIP-L4-009, SPH-CHIP-L4-006, SPH-CHIP-L4-007, SPH-CHIP-L4-005, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

/// One step of the reset handler, as the recording steps see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Pins,
    Vectors,
    Identity,
    Clocks,
    SafeState(StartFault),
}

/// Steps that record their order, with the result of the identity check and of the clock setting.
struct Recording {
    identity: bool,
    clocks: Result<(), ClockFault>,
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
    fn configure_clocks(&mut self) -> Result<(), ClockFault> {
        self.steps.push(Step::Clocks);
        self.clocks
    }
    fn enter_safe_state(&mut self, cause: StartFault) {
        self.steps.push(Step::SafeState(cause));
    }
}

/// Gives the steps of one reset.
fn steps_of(identity: bool, clocks: Result<(), ClockFault>) -> Vec<Step> {
    let mut recording = Recording {
        identity,
        clocks,
        steps: Vec::new(),
    };
    reset_sequence(&mut recording);
    recording.steps
}

/// The controlled pins come first, the vector table and the identity before each clock register
/// (SPH-CHIP-L4-005, SPH-CHIP-L4-007, SPH-CHIP-L4-006).
/// @relation(SPH-CHIP-L4-005, SPH-CHIP-L4-007, SPH-CHIP-L4-006, scope=function, role=Verifies)
#[test]
fn the_pins_come_first_and_the_identity_before_the_clocks() {
    assert_eq!(
        steps_of(true, Ok(())),
        [Step::Pins, Step::Vectors, Step::Identity, Step::Clocks]
    );
}

/// Another chip gives the safe state before a clock register is written (SPH-CHIP-L4-007).
/// @relation(SPH-CHIP-L4-007, scope=function, role=Verifies)
#[test]
fn another_chip_gives_the_safe_state_before_the_clocks() {
    assert_eq!(
        steps_of(false, Ok(())),
        [
            Step::Pins,
            Step::Vectors,
            Step::Identity,
            Step::SafeState(StartFault::Identity)
        ]
    );
}

/// A clock that does not become ready gives the safe state with its step (SPH-CHIP-L4-009).
/// @relation(SPH-CHIP-L4-009, scope=function, role=Verifies)
#[test]
fn a_clock_fault_gives_the_safe_state() {
    let steps = steps_of(true, Err(ClockFault::Hse));
    assert_eq!(
        steps.last(),
        Some(&Step::SafeState(StartFault::Clock(ClockFault::Hse)))
    );
}
