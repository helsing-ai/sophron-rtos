// @relation(SPH-CHIP-H7-002, SPH-CHIP-H7-003, SPH-CHIP-H7-004, SPH-CHIP-H7-006, SPH-CHIP-H7-009, SPH-CHIP-H7-042, SPH-PORT-059, SPH-PORT-060, SPH-CHIP-H7-047, SPH-CHIP-H7-046, SPH-CHIP-H7-052, SPH-PORT-114, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The order of the steps of the reset handler. The register access of each step is in the target
//! build; the order is here, so that a host test records it.

use crate::safe::starts_rom_bootloader;

/// The steps of the reset handler. The target build gives each step its register access.
pub trait ResetSteps {
    /// Puts each controlled pin of the board in its inactive state (SPH-CHIP-H7-002).
    fn pins_inactive(&mut self);
    /// Points the vector table at the vector table of the kernel image (SPH-CHIP-H7-003).
    fn use_kernel_vectors(&mut self);
    /// Reads the request word of the safe state of a debug build, and clears it (SPH-CHIP-H7-009).
    fn take_request(&mut self) -> u32;
    /// Starts the ROM bootloader. On the target, the step does not return.
    fn start_rom_bootloader(&mut self);
    /// Keeps the processor clock in Sleep mode for the debugger (SPH-CHIP-H7-042).
    fn keep_debug_in_sleep(&mut self);
    /// Enables the debug clocks, reads CPUID and DBGMCU_IDC, and tells whether they name the chip
    /// line of the chip layer (SPH-CHIP-H7-047).
    fn identity_holds(&mut self) -> bool;
    /// Enters the safe state. On the target, the step does not return.
    fn enter_safe_state(&mut self);
    /// Writes each sleep clock register of the processor with its reset value (SPH-CHIP-H7-052).
    fn restore_sleep_clocks(&mut self);
    /// Sets the processor clock from the oscillator of the board (SPH-CHIP-H7-004).
    fn configure_clocks(&mut self);
    /// Starts the clock security system on HSE (SPH-CHIP-H7-046), reads RCC_CR back, and tells
    /// whether it holds HSECSSON (SPH-PORT-114).
    fn enable_clock_security(&mut self) -> bool;
}

/// RCC_CR.HSECSSON: the clock security system on HSE (RM0433, section 8.7.2). Software can set it
/// and cannot clear it; a system reset clears it.
pub const CR_HSECSSON: u32 = 1 << 19;

/// Gives the value of RCC_CR from its value `cr` with the clock security system on: HSECSSON is set,
/// and each other bit keeps its value (SPH-CHIP-H7-046).
pub const fn with_clock_security(cr: u32) -> u32 {
    cr | CR_HSECSSON
}

/// Tells whether a value of RCC_CR holds HSECSSON, the read-back of the clock security system
/// (SPH-PORT-114). The other bits belong to the clock setting.
pub const fn clock_security_holds(cr: u32) -> bool {
    cr & CR_HSECSSON != 0
}

/// The offset of RCC_AHB3LPENR, the first sleep clock register of the processor, from the base of
/// the RCC. The others follow it at each next word (RM0433, section 8.7).
pub const SLEEP_CLOCKS_OFFSET: usize = 0x0FC;

/// The reset value of each sleep clock register of the processor, in address order: RCC_AHB3LPENR,
/// RCC_AHB1LPENR, RCC_AHB2LPENR, RCC_AHB4LPENR, RCC_APB3LPENR, RCC_APB1LLPENR, RCC_APB1HLPENR,
/// RCC_APB2LPENR and RCC_APB4LPENR (RM0433, sections 8.7.49 to 8.7.57). A peripheral has a clock in
/// CSleep mode only when its bit in RCC_xxxENR and its bit here are both set (RM0433, section
/// 8.5.11), and earlier code can clear these bits (SPH-CHIP-H7-052).
pub const SLEEP_CLOCKS: [u32; 9] = [
    0xF001_5131,
    0x1E03_C023,
    0xE000_0271,
    0x3128_07FF,
    0x0000_0058,
    0xE8FF_CBFF,
    0x0000_0136,
    0x31D7_3033,
    0x0421_DEAA,
];

/// DBGMCU_CR.DBGSLEEP_D1: the processor clock runs in Sleep mode (RM0433, section 60.5.8).
pub const DBGMCU_CR_DBGSLEEP_D1: u32 = 1;

/// Gives the value of DBGMCU_CR from its value `cr` for a debug build: DBGSLEEP_D1 is set, and the
/// other bits keep their values (SPH-CHIP-H7-042).
pub const fn debug_in_sleep(cr: u32) -> u32 {
    cr | DBGMCU_CR_DBGSLEEP_D1
}

/// Runs the steps of the reset handler in their order: the controlled pins inactive, the vector
/// table of the kernel, the request word, the debug clock of a debug build, the identity of the chip,
/// the sleep clocks, the clocks, then the clock security system on HSE. Each board of the chip layer declares an HSE,
/// because PLL1 runs from it (SPH-CHIP-H7-019), so the clock security system always starts
/// (SPH-CHIP-H7-046). Its failure detection raises the non-maskable interrupt, which the
/// architecture layer gives to the halt entry of the kernel image, and the halt entry commands the
/// safe state (RM0433, section 8.5.3). A clock security system that does not read back gives the
/// safe state (SPH-PORT-114). An identity of another chip gives the safe state before a clock register is
/// written (SPH-CHIP-H7-047).
/// `debug_build` is true when `debug_assertions` is on, and `bootloader` is true when the board ends
/// the safe state of a debug build in the ROM bootloader. A debug build that finds the request starts
/// the ROM bootloader before it sets a clock. The start-up RAM test follows, and the caches come
/// after it, so that the test reaches the RAM and not the data cache (SPH-PORT-085, SPH-CHIP-H7-006).
/// The request word is read before the RAM test, which sets it to zero (SPH-CHIP-H7-009).
pub fn reset_sequence<S: ResetSteps>(steps: &mut S, debug_build: bool, bootloader: bool) {
    steps.pins_inactive();
    // The ROM bootloader starts the image after a download with its own vector table.
    steps.use_kernel_vectors();
    let request = steps.take_request();
    if starts_rom_bootloader(debug_build, bootloader, request) {
        steps.start_rom_bootloader();
        return;
    }
    if debug_build {
        steps.keep_debug_in_sleep();
    }
    if !steps.identity_holds() {
        steps.enter_safe_state();
        return;
    }
    steps.restore_sleep_clocks();
    steps.configure_clocks();
    if !steps.enable_clock_security() {
        steps.enter_safe_state();
    }
}

#[cfg(test)]
mod tests;
