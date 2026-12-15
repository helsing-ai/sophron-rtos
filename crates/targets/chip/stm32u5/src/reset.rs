// @relation(SPH-CHIP-U5-004, SPH-CHIP-U5-005, SPH-CHIP-U5-006, SPH-CHIP-U5-011, SPH-CHIP-U5-022, SPH-PORT-059, SPH-PORT-060, SPH-PORT-099, SPH-CHIP-U5-028, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The order of the steps of the reset handler. The register access of each step is in the target
//! build; the order is here, so that a host test records it.

/// The reads of a status register before a wait of the clock setting or of the ICACHE gives up. Each
/// read takes at least one cycle of a processor clock of at most 160 MHz, so the bound is at least
/// 2.5 ms. DS13086 gives at most 76 µs for the longest of the waits (SPH-CHIP-U5-006,
/// SPH-CHIP-U5-011).
pub const READY_POLLS: u32 = 400_000;

/// The steps of the reset handler. The target build gives each step its register access.
pub trait ResetSteps {
    /// Puts each controlled pin of the board in its inactive state (SPH-CHIP-U5-004).
    fn pins_inactive(&mut self);
    /// Points VTOR_S at the vector table of the kernel image (SPH-CHIP-U5-005).
    fn use_kernel_vectors(&mut self);
    /// Reads CPUID and DBGMCU_IDCODE, and tells whether they name the chip line of the chip layer
    /// (SPH-CHIP-U5-022).
    fn identity_holds(&mut self) -> bool;
    /// Enters the safe state. On the target, the step does not return.
    fn enter_safe_state(&mut self);
    /// Writes the reset value to each Sleep and Stop clock register (SPH-CHIP-U5-028).
    fn restore_sleep_clocks(&mut self);
    /// Sets the system clock to 160 MHz from PLL1 and HSI16. Gives false when a ready flag or the
    /// read-back of the flash wait states does not come within [`READY_POLLS`] reads
    /// (SPH-CHIP-U5-006).
    fn configure_clocks(&mut self) -> bool;
    /// Invalidates the ICACHE, selects its 2-way mode and enables it. Gives false, with the ICACHE
    /// disabled, when an invalidation does not end within [`READY_POLLS`] reads (SPH-CHIP-U5-011).
    fn enable_icache(&mut self) -> bool;
}

/// The offset from the base of the RCC of each Sleep and Stop clock register: RCC_AHB1SMENR,
/// RCC_AHB2SMENR1, RCC_AHB2SMENR2, RCC_AHB3SMENR, RCC_APB1SMENR1, RCC_APB1SMENR2, RCC_APB2SMENR and
/// RCC_APB3SMENR (RM0456, sections 11.8.37 to 11.8.44). A peripheral has a clock in Sleep mode only
/// when its bit in RCC_xxxENR and its bit here are both set (RM0456, section 11.4.24), and earlier
/// code can clear these bits (SPH-CHIP-U5-028).
pub const SLEEP_CLOCK_OFFSETS: [usize; 8] =
    [0x0B0, 0x0B4, 0x0B8, 0x0BC, 0x0C4, 0x0C8, 0x0CC, 0x0D0];

/// The reset value of each Sleep and Stop clock register (RM0456, sections 11.8.37 to 11.8.44).
pub const SLEEP_CLOCKS_RESET: u32 = 0xFFFF_FFFF;

/// Runs the steps of the reset handler in their order: the controlled pins inactive, the vector
/// table of the kernel, the identity of the chip, the sleep clocks, the clocks, then the ICACHE. An identity of another
/// chip gives the safe state before a clock register is written (SPH-CHIP-U5-022). A clock or an
/// ICACHE invalidation that does not become ready gives the safe state (SPH-CHIP-U5-006,
/// SPH-CHIP-U5-011). The start-up RAM test follows; the ICACHE caches only fetches, so the test
/// reaches the RAM.
pub fn reset_sequence<S: ResetSteps>(steps: &mut S) {
    steps.pins_inactive();
    // The RSS and the system bootloader can start the image with their own vector table.
    steps.use_kernel_vectors();
    if !steps.identity_holds() {
        steps.enter_safe_state();
        return;
    }
    steps.restore_sleep_clocks();
    if !steps.configure_clocks() {
        steps.enter_safe_state();
        return;
    }
    if !steps.enable_icache() {
        steps.enter_safe_state();
    }
}

#[cfg(test)]
mod tests;
