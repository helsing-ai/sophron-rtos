// @relation(SPH-CHIP-L4-006, SPH-CHIP-L4-007, SPH-CHIP-L4-005, SPH-CHIP-L4-009, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The order of the steps of the reset handler. The register access of each step is in the target
//! build; the order is here, so that a host test records it.
//!
//! The architecture layer runs before the first step with PRIMASK set, and before the first trap it
//! disables and clears each interrupt of the NVIC and clears BASEPRI (SPH-CHIP-L4-006). The reset flags
//! are cleared when the chip layer starts (SPH-CHIP-L4-014).

use crate::clocks::ClockFault;

/// The cause of a safe state that the reset handler commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartFault {
    /// CPUID or DBGMCU_IDCODE names another chip (SPH-CHIP-L4-007).
    Identity,
    /// A step of the clock setting did not complete (SPH-CHIP-L4-009).
    Clock(ClockFault),
}

/// The steps of the reset handler. The target build gives each step its register access.
pub trait ResetSteps {
    /// Drives each controlled pin of the board to its inactive level (SPH-CHIP-L4-005).
    fn pins_inactive(&mut self);
    /// Points VTOR at the vector table of the kernel image.
    fn use_kernel_vectors(&mut self);
    /// Reads CPUID and DBGMCU_IDCODE, and tells whether they name the chip of the variant
    /// (SPH-CHIP-L4-007).
    fn identity_holds(&mut self) -> bool;
    /// Writes the sleep-mode clock enables with their reset values (SPH-CHIP-L4-013), then sets the clock
    /// tree of SPH-CHIP-L4-009.
    fn configure_clocks(&mut self) -> Result<(), ClockFault>;
    /// Enters the safe state for `cause`. On the target, the step does not return.
    fn enter_safe_state(&mut self, cause: StartFault);
}

/// Runs the steps of the reset handler in their order: the controlled pins inactive, the vector
/// table of the kernel, the identity of the chip, then the clocks. An identity of another chip gives
/// the safe state before a clock register is written (SPH-CHIP-L4-007), and a clock that does not become
/// ready gives the safe state (SPH-CHIP-L4-009). The start-up RAM test follows.
pub fn reset_sequence<S: ResetSteps>(steps: &mut S) {
    steps.pins_inactive();
    // Earlier code can leave VTOR at the image, but SPH-CHIP-L4-006 forbids the assumption.
    steps.use_kernel_vectors();
    if !steps.identity_holds() {
        steps.enter_safe_state(StartFault::Identity);
        return;
    }
    let clocks = steps.configure_clocks();
    if let Err(fault) = clocks {
        steps.enter_safe_state(StartFault::Clock(fault));
    }
}

#[cfg(test)]
mod tests;
