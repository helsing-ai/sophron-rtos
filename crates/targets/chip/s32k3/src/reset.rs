// @relation(SPH-CHIP-S32K3-003, SPH-CHIP-S32K3-006, SPH-CHIP-S32K3-008, SPH-PORT-059, SPH-PORT-060, SPH-PORT-099, SPH-CHIP-S32K3-024, SPH-CHIP-S32K3-025, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The order of the steps of the reset handler, and the routing of the interrupts to CM7_0. The
//! register access is in the target build; the order and the values are here, so that a host test
//! records them.

use crate::clock::ALARM_IRQ;
use crate::faults::FAULT_IRQS;
use hs_sophron_table::Table;

/// The SRAM, which the start-up test writes with 64-bit writes before any read
/// (SPH-CHIP-S32K3-003, SPH-PORT-085).
pub const SRAM_START: u32 = 0x2040_0000;
/// The end of the SRAM: 768 KiB above [`SRAM_START`].
pub const SRAM_END: u32 = 0x204C_0000;

/// The routing word of MSCM_IRSPRCn, one 16-bit register for each interrupt (S32K3 reference manual,
/// section 7.6.3.44): LOCK (bit 15) and M7_0 (bit 0). LOCK holds the routing until reset.
pub const ROUTE_CM7_0_LOCKED: u16 = 0x8001;

/// The steps of the reset handler. The target build gives each step its register access.
pub trait ResetSteps {
    /// Puts each controlled pin of the board in its inactive state (SPH-CHIP-S32K3-008).
    fn pins_inactive(&mut self);
    /// Tells whether the processor and the chip identity name the S32K358 (SPH-PORT-099).
    fn identity_holds(&mut self) -> bool;
    /// Starts the clocks and the time base. Gives false when a step does not complete
    /// (SPH-CHIP-S32K3-004, SPH-CHIP-S32K3-005).
    fn start_clocks(&mut self) -> bool;
    /// Enters the safe state. On the target, the step does not return.
    fn enter_safe_state(&mut self);
}

/// Runs the steps of the reset handler in their order: the controlled pins inactive, the identity of
/// the chip, then the clocks and the time base. An identity of another chip gives the safe state
/// before a clock register is written, and a clock that does not start gives the safe state. No step
/// reads the SRAM: the start-up RAM test follows, and its first element writes each double word of
/// the SRAM (SPH-CHIP-S32K3-003, SPH-PORT-085).
pub fn reset_sequence<S: ResetSteps>(steps: &mut S) {
    steps.pins_inactive();
    if !steps.identity_holds() {
        steps.enter_safe_state();
        return;
    }
    if !steps.start_clocks() {
        steps.enter_safe_state();
    }
}

/// A writer of the routing of an interrupt. The target build writes MSCM_IRSPRCn of the interrupt,
/// which takes 16-bit accesses only.
pub trait RoutingWrites {
    /// Writes `value` to the routing register of interrupt `irq`.
    fn route(&mut self, irq: u8, value: u16);
}

/// Routes the alarm, the fault interrupts of the ERM, of the FCCU and of CMU_0, and each interrupt of
/// the image table to CM7_0 only, and locks each routing (SPH-CHIP-S32K3-006, SPH-CHIP-S32K3-024,
/// SPH-CHIP-S32K3-025, SPH-CHIP-S32K3-045).
pub fn route_interrupts<W: RoutingWrites>(writer: &mut W, table: &Table<'_>) {
    writer.route(ALARM_IRQ, ROUTE_CM7_0_LOCKED);
    for irq in FAULT_IRQS {
        writer.route(irq, ROUTE_CM7_0_LOCKED);
    }
    for index in 0..table.header().irq_count {
        if let Some(entry) = table.irq(index) {
            writer.route(entry.irq, ROUTE_CM7_0_LOCKED);
        }
    }
}

#[cfg(test)]
mod tests;
