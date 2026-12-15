// @relation(SPH-CHIP-RP2350-001, SPH-CHIP-RP2350-002, SPH-CHIP-RP2350-003, SPH-CHIP-RP2350-004, SPH-CHIP-RP2350-005, SPH-CHIP-RP2350-006, SPH-CHIP-RP2350-007, SPH-CHIP-RP2350-008, SPH-CHIP-RP2350-009, SPH-CHIP-RP2350-010, SPH-CHIP-RP2350-011, SPH-CHIP-RP2350-019, SPH-PORT-058, SPH-PORT-059, SPH-PORT-061, SPH-PORT-062, SPH-PORT-063, SPH-PORT-064, SPH-CHIP-RP2350-024, SPH-CHIP-RP2350-025, SPH-CHIP-RP2350-026, SPH-PORT-085, SPH-PORT-099, SPH-CHIP-RP2350-027, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The Sophron chip layer for the RP2350 on its Arm cores (SPH-CHIP-RP2350-001). Core 0 starts core 1
//! in its domain when core 1 runs a task (SPH-CHIP-RP2350-013, SPH-CHIP-RP2350-014).
//!
//! The boot block is an IMAGE_DEF block for a Secure Arm executable (SPH-CHIP-RP2350-002). The reset
//! handler drives each controlled pin to its inactive level (SPH-CHIP-RP2350-008), starts the
//! crystal and gives TIMER0 a tick of 1 µs (SPH-CHIP-RP2350-003). TIMER0 counts 64 bits, and alarm 0
//! is the kernel alarm (SPH-CHIP-RP2350-004). When the shim core boots, the chip layer releases the
//! peripherals of the tasks from reset, gives their pins their functions, and opens each of them,
//! and no other peripheral, to unprivileged code in ACCESSCTRL (SPH-CHIP-RP2350-005,
//! SPH-CHIP-RP2350-006). A restart resets the peripherals of the task by their RESETS bits
//! (SPH-CHIP-RP2350-007). The safe state drives the controlled pins, holds the named peripherals in
//! reset and records a word that a debugger reads (SPH-CHIP-RP2350-009). The chip claims no DMA
//! isolation (SPH-CHIP-RP2350-010). It claims no hardware fault detection of the safety core and
//! no bound on the interference of core 1 with core 0 (SPH-CHIP-RP2350-019). When a task owns the
//! USB controller, the chip layer runs clk_usb from PLL_USB at 48 MHz and clk_sys from PLL_SYS at
//! 150 MHz (SPH-CHIP-RP2350-011). The RP2350 has no RAM error detection, so the chip layer gives no
//! memory error report and no memory error step; it has no CRC unit that computes CRC-32C, so it
//! gives no CRC operation (SPH-CHIP-RP2350-027).
//!
//! The values and the decisions are here for the host tests; the register access is in the target
//! build only.
#![cfg_attr(not(test), no_std)]
#![deny(unsafe_code)]
#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::float_arithmetic,
    clippy::integer_division,
    clippy::large_stack_arrays,
    clippy::mem_forget,
    clippy::string_slice
)]

/// The name of the chip layer, as a board declaration names it. The kernel build checks it against
/// the board (SPH-BLD-034).
pub const CHIP_NAME: &str = "rp2350";

/// The DMA isolation claim of the chip layer: true when it confines each bus master to its DMA
/// buffers (SPH-PORT-062, SPH-PORT-076). The chip layer does not configure the bus access control of a DMA initiator. The kernel build checks the claim against the board
/// declaration (SPH-BLD-046).
pub const DMA_ISOLATION: bool = false;

mod access;
mod boot;
mod clock;
mod cores;
mod device_id;
mod domain;
mod identity;
mod mechanisms;
mod peripherals;
mod pins;
mod pll;
#[cfg(target_os = "none")]
#[allow(
    unsafe_code,
    reason = "the memory preparation runs before a stack exists"
)]
mod prepare;
mod ram;
mod registers;
mod safe;
mod selftest;
mod start;
#[cfg(target_os = "none")]
#[allow(
    unsafe_code,
    reason = "the image words of core 1, the shared memory, and the symbols of the kernel image"
)]
mod target;

pub use access::{ACCESS_SU, ENDPOINTS, Endpoint, access_word, endpoint_at, opened};
pub use boot::IMAGE_DEF;
pub use clock::{
    ALARM_IRQ, CLOCK_ENABLES, CLOCK_ENABLES_OFFSET, MAX_ALARM_US, MIN_ALARM_US, Oscillator,
    alarm_target, oscillator, ticks_per_us,
};
pub use cores::{
    COPY_ATTEMPTS, CORE1_ALARM_IRQ, DOORBELL_IRQ, DOORBELL_SOURCE, DOORBELL_SOURCES, LAUNCH_STEPS,
    TIME_OFFSET_US, doorbell_source, launch_words, next_launch_step, offsets_agree,
};
pub use device_id::{
    CHIPID_BITS, CHIPID_WORDS, CORE1_DEVICE_ID, OTP_DATA_GUARDED_BASE, device_id_of,
};
pub use domain::{
    BUS_CORE0, BUS_CORE1, BUS_DBG, BUS_DMA, BUS_NSP, BUS_NSU, BUS_SP, BUS_SU, CORE0_BANKS,
    CORE1_BANKS, CORESIGHT_PERIPH, FIRST_BUS, FORCE_CORE_NS, FORCE_CORE1_NS, FREE_BANK,
    GPIO_NSMASK, LAST_BUS, LOCK, LOCK_CORE1, LOCK_CORE1_DMA, PASSWORD, ROM, SHARED_BANK, SRAM0,
    TIMER1, XIP_MAIN, core1_passes, domain_value, domain_word, memory_access, peripheral_access,
    reads_back, sram,
};
pub use identity::{CHIP_ID_PART_MASK, CORTEX_M33, CPUID_MASK, RP2350, SYSINFO_BASE, is_rp2350};
pub use mechanisms::SAFETY_MECHANISMS;
pub use peripherals::{
    BoardPin, ISOLATES_EACH_PIN, InterruptLine, READ_ONLY_AREAS, SAFETY_TASK_AREAS,
    TASK_PERIPHERAL_AREAS, TASK_PERIPHERALS, TaskPeripheral, board_pin, interrupt_line,
    is_peripheral_pin, pin_count, port_pins, reset_mask, task_peripheral, with_card_detect,
    with_link, with_pins, with_vbus_detect,
};
pub use pins::{
    ControlledPin, PAD_IE, PAD_ISO, PAD_PDE, PAD_PUE, Stop, controlled_pin, pad_word,
    safe_state_stop,
};
pub use pll::{PllSetting, SYS_HZ, USB_HZ, sys_setting, usb_setting};
#[cfg(target_os = "none")]
pub use prepare::sophron_prepare_memory;
pub use ram::{SRAM, SRAM_BANKS, TESTED_RAM, open_to_core0};
pub use safe::{SAFE_STATE_ENTERED, safe_state_resets};
pub use selftest::{CRC_PART_BOUND_US, CRC_PART_BYTES, SELF_TEST_STEPS};
pub use start::{
    AccessRegisters, BUS_REGISTERS, DomainPlan, StartSteps, domain_held, lock_domain,
    program_domain, set_domain, start_in_domain,
};
#[cfg(target_os = "none")]
pub use target::{
    Core1SecretClear, OtherCores, Restarts, Rp2350, Rp2350Core1, SOPHRON_SAFE_STATE,
    enter_core1_safe_state, enter_safe_state, reset, start_up,
};

#[cfg(test)]
mod tests;
