// @relation(DEMO-QEMU-001, SPH-CHIP-MPS2-001, SPH-CHIP-MPS2-002, SPH-PORT-026, SPH-PORT-027, SPH-CHIP-MPS2-003, SPH-PORT-062, SPH-PORT-085, SPH-PORT-099, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The Sophron chip layer for the QEMU MPS2 machines mps2-an386 and mps2-an500 (DEMO-QEMU-001). Both
//! have the same CMSDK peripherals at the same addresses.
//!
//! Counter 1 of the CMSDK dual timer counts down from `u32::MAX` at the 25 MHz system clock, and
//! [`Clock`] extends it to a 64-bit time in microseconds. Counter 2 is a one-shot alarm on
//! interrupt 10 (SPH-CHIP-MPS2-001). The safe state stops the emulator through semihosting with a
//! non-zero exit status (SPH-CHIP-MPS2-002). The arithmetic is here for the host tests; the register
//! access and semihosting are in the target build only.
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
pub const CHIP_NAME: &str = "qemu-mps2";

/// The DMA isolation claim of the chip layer: true when it confines each bus master to its DMA
/// buffers (SPH-PORT-062, SPH-PORT-076). The machine has no bus-level access controller. The kernel build checks the claim against the board
/// declaration (SPH-BLD-046).
pub const DMA_ISOLATION: bool = false;

/// The device ID of the emulated machines: none. The SCC ID register holds one constant for each
/// board model, so it is not a unique ID (SPH-CHIP-MPS2-003).
pub const DEVICE_ID: Option<hs_sophron_task::DeviceId> = None;

mod clock;
mod identity;
mod mechanisms;
mod peripherals;
#[cfg(all(target_os = "none", target_arch = "arm"))]
#[allow(
    unsafe_code,
    reason = "the memory preparation runs before a stack exists"
)]
mod prepare;
mod ram;
mod selftest;
#[cfg(target_os = "none")]
#[allow(
    unsafe_code,
    reason = "the register access and semihosting of the target"
)]
mod target;

pub use clock::{ALARM_IRQ, Clock, TICKS_PER_US, alarm_ticks};
pub use identity::{CPUID_MASK, SCC_BASE, SCC_ID_MASK, SCC_ID_OFFSET, Variant, variant_of};
pub use mechanisms::SAFETY_MECHANISMS;
pub use peripherals::{
    BoardPin, ControlledPin, ISOLATES_EACH_PIN, InterruptLine, Oscillator, READ_ONLY_AREAS,
    SAFETY_TASK_AREAS, Stop, TASK_PERIPHERAL_AREAS, TASK_PERIPHERALS, TaskPeripheral, board_pin,
    controlled_pin, interrupt_line, is_peripheral_pin, oscillator, pin_count, port_pins,
    safe_state_stop, task_peripheral, with_card_detect, with_link, with_pins, with_vbus_detect,
};
#[cfg(all(target_os = "none", target_arch = "arm"))]
pub use prepare::sophron_prepare_memory;
pub use ram::{SSRAM23, TESTED_RAM};
pub use selftest::{CRC_PART_BOUND_US, CRC_PART_BYTES, SELF_TEST_STEPS};
#[cfg(target_os = "none")]
pub use target::{QemuMps2, exit, halt, halt_with_secrets, start_up, write};
