// @relation(SPH-CHIP-H7-002, SPH-CHIP-H7-008, SPH-CHIP-H7-007, SPH-CHIP-H7-009, SPH-CHIP-H7-001, SPH-CHIP-H7-003, SPH-CHIP-H7-004, SPH-CHIP-H7-006, SPH-CHIP-H7-010, SPH-CHIP-H7-005, SPH-CHIP-H7-011, SPH-CHIP-H7-012, SPH-CHIP-H7-013, SPH-PORT-026, SPH-PORT-027, SPH-BLD-016, SPH-BLD-031, SPH-PORT-059, SPH-PORT-061, SPH-PORT-058, SPH-PORT-060, SPH-PORT-062, SPH-PORT-065, SPH-CHIP-H7-018, SPH-CHIP-H7-019, SPH-CHIP-H7-020, SPH-CHIP-H7-021, SPH-CHIP-H7-022, SPH-CHIP-H7-023, SPH-PORT-070, SPH-PORT-071, SPH-CHIP-H7-031, SPH-PORT-085, SPH-CHIP-H7-047, SPH-PORT-099, SPH-CHIP-H7-045, SPH-PORT-101, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The Sophron chip layer for the STM32H743 and the STM32H753 (SPH-CHIP-H7-001). It
//! uses no peripheral that only one of the two variants has.
//!
//! The reset handler puts the controlled pins of the board in their inactive state before anything
//! else (SPH-CHIP-H7-002), then points the vector table at the kernel (SPH-CHIP-H7-003), sets the
//! processor clock to 480 MHz (SPH-CHIP-H7-004) and enables the caches (SPH-CHIP-H7-006). Each
//! processor register is reached through the processor operations of the architecture layer
//! (SPH-PORT-065). The board declaration gives the HSE oscillator (SPH-CHIP-H7-019) and the pins of
//! each peripheral (SPH-CHIP-H7-022); the chip layer checks both. The kernel image takes the
//! architecture layer with write-back task memory (SPH-CHIP-H7-023). TIM2 counts up at 1 MHz, and [`Clock`]
//! extends it to a 64-bit time; its compare channel 1 is the alarm (SPH-CHIP-H7-007). The safe state
//! halts in a release build (SPH-CHIP-H7-008), and returns to the ROM bootloader in a debug build
//! (SPH-CHIP-H7-009). Before the first task starts, the reset handler enables the clock and the pins of
//! each peripheral of the tasks, and of no other (SPH-PORT-027). The values and the decisions are
//! here for the host tests; the register access is in the target build only. The chip has no
//! bus-level access controller, so the target layer claims no DMA isolation (SPH-CHIP-H7-012).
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
pub const CHIP_NAME: &str = "stm32h7x3";

/// The DMA isolation claim of the chip layer: true when it confines each bus master to its DMA
/// buffers (SPH-PORT-062, SPH-PORT-076). The chip has no bus-level access controller (SPH-PORT-062). The kernel build checks the claim against the board
/// declaration (SPH-BLD-046).
pub const DMA_ISOLATION: bool = false;

mod clock;
mod clocks;
mod controlled;
mod crc_unit;
mod device_id;
mod identity;
mod lines;
mod mechanisms;
mod memory_errors;
mod peripherals;
mod pins;
#[cfg(all(target_os = "none", target_arch = "arm"))]
#[allow(
    unsafe_code,
    reason = "the memory preparation runs before a stack exists"
)]
mod prepare;
#[cfg(kani)]
mod proofs;
mod ram;
mod registers;
mod reset;
mod restore;
mod safe;
mod selftest;
#[cfg(target_os = "none")]
#[allow(unsafe_code, reason = "the register access of the target")]
mod target;
mod tcm;

pub use clock::{ALARM_IRQ, Clock, MAX_ALARM_US, alarm_compare};
pub use clocks::{
    AHB_HZ, ClockSetting, Oscillator, PLL_P_DIVIDER, PLL_Q_DIVIDER, PROCESSOR_HZ, SDMMC_KERNEL_HZ,
    SERIAL_BUS_KERNEL_HZ, TIMER_HZ, TIMER_PRESCALER, USART_KERNEL_HZ, VCO_HZ, fdcan_kernel_hz,
    oscillator, setting,
};
pub use controlled::{ControlledPin, Stop, StopWrite, controlled_pin, safe_state_stop};
pub use crc_unit::{
    CR_VALUE, CRC_INITIAL, CRC_POLYNOMIAL, FLASH_END, FLASH_START, UnitWrites, data_word, finish,
    in_flash, unit_writes,
};
pub use device_id::{UID_BASE, UID_BITS, UID_WORDS, device_id_of};
pub use identity::{
    CORTEX_M7, CPUID_MASK, DBGMCU_BASE, DBGMCU_CR_DEBUG_CLOCKS, DEV_ID_MASK, DEV_ID_STM32H74X,
    is_stm32h74x, with_debug_clocks,
};
pub use lines::{Edge, InterruptLine, interrupt_line, is_line_irq, line_bit, port_selection};
pub use mechanisms::{FAULT_PATH_BOUND_US, SAFETY_MECHANISMS};
pub use memory_errors::{
    ErrorReport, FAULT_IRQS, FLASH_BANK2, FLASH_CCR, FLASH_CR, FLASH_DBECCERR, FLASH_ECC_IE,
    FLASH_IRQ, FLASH_KEYR, FLASH_KEYS, FLASH_LOCK, FLASH_SNECCERR, FLASH_SR, FaultSource,
    RAMECC_DOUBLE, RAMECC_IER_VALUE, RAMECC_IRQ, RAMECC_MCR_VALUE, RAMECC_SEDCF, RAMECC_UNITS,
    fault_source, flash_ecc_holds, flash_report, monitor_cr_offset, monitor_sr_offset,
    no_corrected_error, ramecc_clear, ramecc_monitor_holds, ramecc_report, ramecc_unit_holds,
    with_flash_ecc_interrupts,
};
pub use peripherals::{
    AHB1LP_USB2_ULPI, CR3_USB33DEN, CR3_USBREGEN, ClockEnables, ISOLATES_EACH_PIN, PMCR_EPIS,
    PMCR_EPIS_RMII, READ_ONLY_AREAS, SAFETY_TASK_AREAS, TASK_PERIPHERAL_AREAS, TASK_PERIPHERALS,
    TaskPeripheral, clock_enables, is_peripheral_pin, needs_ethernet, needs_usb, pin_count,
    port_pins, reset_bits, rmii_selection, task_peripheral, usb_sleep_clocks, usb_supply,
    with_card_detect, with_link, with_pins, with_vbus_detect,
};
pub use pins::{
    AlternateFunction, BoardPin, Candidate, OutputType, PORT_COUNT, Pin, Signal, Speed, board_pin,
    covers_each_signal,
};
#[cfg(all(target_os = "none", target_arch = "arm"))]
pub use prepare::sophron_prepare_memory;
pub use ram::{AXI_SRAM, DTCM, TESTED_DOUBLES, TESTED_WORDS};
pub use reset::{
    CR_HSECSSON, DBGMCU_CR_DBGSLEEP_D1, ResetSteps, SLEEP_CLOCKS, SLEEP_CLOCKS_OFFSET,
    clock_security_holds, debug_in_sleep, reset_sequence, with_clock_security,
};
pub use restore::{PortState, level_word, restored};
pub use safe::{DFU_REQUEST, STARTS_ROM_BOOTLOADER, SafeState, safe_state, starts_rom_bootloader};
pub use selftest::{
    CRC_PART_BOUND_US, CRC_PART_BYTES, ERRORS_BOUND_US, FLASH_ERRORS_STEP, RAM_ERRORS_STEP,
    SELF_TEST_STEPS,
};
#[cfg(target_os = "none")]
pub use target::{Restarts, SafeOutputs, Stm32h7x3, enter_safe_state, reset, start_up};
pub use tcm::{DTCMCR, DTCMCR_VALUE};
