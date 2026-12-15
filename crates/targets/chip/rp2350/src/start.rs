// @relation(SPH-MC-022, SPH-CHIP-RP2350-013, SPH-CHIP-RP2350-014, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The order of the start of an Arm core 1 in its domain: program ACCESSCTRL, lock it, read each
//! register back and compare it with the value written, and only then release core 1. A difference
//! commands the safe state before core 1 runs (SPH-MC-022, SPH-CHIP-RP2350-013). The register access
//! of each step is in the target build; the order and the comparison are here, so that a host test
//! records them.

use crate::domain::{
    FIRST_BUS, FORCE_CORE_NS, FORCE_CORE1_NS, GPIO_NSMASK, LOCK, LOCK_CORE1, LOCK_CORE1_DMA,
    PASSWORD, domain_word, reads_back,
};
use hs_sophron_table::RegionEntry;

/// The number of bus registers of ACCESSCTRL, from ROM (0x014) to XIP_AUX (0x0e8).
pub const BUS_REGISTERS: usize = 54;

/// The registers of ACCESSCTRL, at their offsets (RP2350 datasheet, section 10.6). The target build
/// gives the register access.
pub trait AccessRegisters {
    /// Reads the register at `offset`.
    fn read(&mut self, offset: u32) -> u32;
    /// Writes `value` to the register at `offset`.
    fn write(&mut self, offset: u32, value: u32);
}

/// The steps of the start of an Arm core 1 after the domain setting. The target build gives each
/// step its register access.
pub trait StartSteps: AccessRegisters {
    /// Releases core 1 from reset and gives it the launch sequence of the boot ROM. Gives false when
    /// core 1 does not start (SPH-CHIP-RP2350-014).
    fn release(&mut self) -> bool;
    /// Enters the safe state. On the target, the step does not return.
    fn enter_safe_state(&mut self);
}

/// The words that core 0 wrote to the bus registers of ACCESSCTRL, in offset order from
/// [`FIRST_BUS`]: the domain plan of core 1 that the read-back compares with (SPH-MC-022).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DomainPlan {
    /// The word of each bus register, with the password.
    pub words: [u32; BUS_REGISTERS],
}

/// Gives the offset of bus register `index` of the plan.
fn bus_offset(index: usize) -> u32 {
    let Ok(index) = u32::try_from(index) else {
        return u32::MAX;
    };
    FIRST_BUS.saturating_add(index.saturating_mul(4))
}

/// Writes the domain of core 1 into each bus register of ACCESSCTRL from the regions of the image
/// table, clears GPIO_NSMASK and sets FORCE_CORE_NS for core 1. Gives the words written
/// (SPH-CHIP-RP2350-013).
pub fn program_domain<R: AccessRegisters>(
    registers: &mut R,
    regions: &[RegionEntry],
) -> DomainPlan {
    let mut plan = DomainPlan {
        words: [0; BUS_REGISTERS],
    };
    for (index, word) in plan.words.iter_mut().enumerate() {
        let offset = bus_offset(index);
        *word = domain_word(offset, registers.read(offset), regions);
        registers.write(offset, *word);
    }
    for mask in GPIO_NSMASK {
        registers.write(mask, 0);
    }
    registers.write(FORCE_CORE_NS, PASSWORD | FORCE_CORE1_NS);
    plan
}

/// Locks ACCESSCTRL for core 1. The DMA bit is locked from reset (SPH-CHIP-RP2350-013).
pub fn lock_domain<R: AccessRegisters>(registers: &mut R) {
    registers.write(LOCK, PASSWORD | LOCK_CORE1);
}

/// Reads each register of the domain back and compares it with `plan`: each bus register holds the
/// access bits of its word, GPIO_NSMASK reads 0, FORCE_CORE_NS holds the bit of core 1, and
/// ACCESSCTRL_LOCK holds core 1 and the DMA. Each register is read once and none is written, so a
/// later comparison with the same plan finds a register that changed after the boot. Gives false
/// when one of them differs (SPH-MC-022, SPH-MC-023).
/// @relation(SPH-MC-022, SPH-MC-023, scope=function, role=Implements)
pub fn domain_held<R: AccessRegisters>(registers: &mut R, plan: &DomainPlan) -> bool {
    let mut held = true;
    for (index, word) in plan.words.iter().enumerate() {
        if !reads_back(*word, registers.read(bus_offset(index))) {
            held = false;
        }
    }
    for mask in GPIO_NSMASK {
        if registers.read(mask) != 0 {
            held = false;
        }
    }
    let forced = registers.read(FORCE_CORE_NS) & FORCE_CORE1_NS != 0;
    let locked = registers.read(LOCK) & LOCK_CORE1_DMA == LOCK_CORE1_DMA;
    held && forced && locked
}

/// Programs the domain, locks it, and reads it back; true when each register holds the value
/// written (SPH-MC-022, SPH-CHIP-RP2350-013).
pub fn set_domain<R: AccessRegisters>(registers: &mut R, regions: &[RegionEntry]) -> bool {
    let plan = program_domain(registers, regions);
    lock_domain(registers);
    domain_held(registers, &plan)
}

/// Starts an Arm core 1 in its domain in the order of SPH-MC-022: the domain programmed, locked and
/// read back, then core 1 released. A read-back that differs from the plan, or a core 1 that does
/// not start, gives the safe state.
pub fn start_in_domain<S: StartSteps>(steps: &mut S, regions: &[RegionEntry]) {
    if !set_domain(steps, regions) {
        steps.enter_safe_state();
        return;
    }
    if !steps.release() {
        steps.enter_safe_state();
    }
}

#[cfg(test)]
mod tests;
