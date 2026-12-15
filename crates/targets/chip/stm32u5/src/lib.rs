// @relation(SPH-CHIP-U5-001, SPH-CHIP-U5-002, SPH-CHIP-U5-003, SPH-CHIP-U5-004, SPH-CHIP-U5-005, SPH-CHIP-U5-006, SPH-CHIP-U5-007, SPH-CHIP-U5-008, SPH-CHIP-U5-009, SPH-CHIP-U5-010, SPH-CHIP-U5-011, SPH-CHIP-U5-012, SPH-CHIP-U5-015, SPH-CHIP-U5-019, SPH-CHIP-U5-020, SPH-CHIP-U5-022, SPH-CHIP-U5-023, SPH-CHIP-U5-024, SPH-CHIP-U5-025, SPH-PORT-026, SPH-PORT-027, SPH-PORT-058, SPH-PORT-059, SPH-PORT-060, SPH-PORT-061, SPH-PORT-062, SPH-PORT-065, SPH-PORT-070, SPH-PORT-071, SPH-PORT-085, SPH-PORT-099, SPH-PORT-101, SPH-BLD-016, SPH-BLD-031, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The Sophron chip layer for the STM32U575 and the STM32U585 with TrustZone enabled
//! (SPH-CHIP-U5-001). It uses no peripheral that only one of the two variants has, and reaches each
//! peripheral through its Secure alias (SPH-CHIP-U5-003).
//!
//! The memory preparation sets the clock of each SRAM (SPH-CHIP-U5-002). The reset handler puts the
//! controlled pins of the board in their inactive state before anything else (SPH-CHIP-U5-004), then
//! points VTOR_S at the kernel (SPH-CHIP-U5-005), checks the identity of the chip (SPH-CHIP-U5-022),
//! sets the system clock to 160 MHz from PLL1 and HSI16 (SPH-CHIP-U5-006, SPH-CHIP-U5-012) and
//! enables the ICACHE (SPH-CHIP-U5-011). Each processor register is reached through the processor
//! operations of the architecture layer (SPH-PORT-065). TIM2 counts up at 1 MHz, and [`Clock`]
//! extends it to a 64-bit time; its compare channel 1 is the alarm (SPH-CHIP-U5-007). Before the
//! first task starts, the chip layer enables the clock and the pins of each peripheral of the tasks,
//! and of no other (SPH-PORT-027), then sets and locks the attributes of the SRAM blocks and of the
//! peripherals, and locks the SAU, VTOR_S and AIRCR (SPH-CHIP-U5-008 to SPH-CHIP-U5-010). The safe
//! state halts in each build (SPH-CHIP-U5-020). The values and the decisions are here for the host
//! tests; the register access is in the target build only. The chip layer claims no DMA isolation
//! (SPH-CHIP-U5-019).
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
pub const CHIP_NAME: &str = "stm32u5";

/// The DMA isolation claim of the chip layer: true when it confines each bus master to its DMA
/// buffers (SPH-PORT-062, SPH-PORT-076). The chip layer claims none (SPH-CHIP-U5-019). The kernel
/// build checks the claim against the board declaration (SPH-BLD-046).
pub const DMA_ISOLATION: bool = false;

mod blocks;
mod clock;
mod clocks;
mod controlled;
mod crc_unit;
mod device_id;
mod icache;
mod identity;
mod lines;
mod locks;
mod mechanisms;
mod nmi;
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
mod supply;
#[cfg(target_os = "none")]
#[allow(unsafe_code, reason = "the register access of the target")]
mod target;

pub use blocks::{
    BLOCK_BYTES, BLOCKS_PER_SUPER_BLOCK, MPCBB_RAMS, SECURE_WORD, SUPER_BLOCK_BYTES, lock_words,
    privilege_word, super_blocks,
};
pub use clock::{ALARM_IRQ, Clock, MAX_ALARM_US, alarm_compare};
pub use clocks::{
    ACR_LATENCY, ACR_PRFTEN, CCIPR1_I2C2SEL, CCIPR1_USART1SEL, CFGR1_SW, CFGR1_SWS, CFGR2_VALUE,
    ClockSetting, FLASH_LATENCY, HSI16_HZ, I2C_KERNEL_HZ, I2C2SEL_HSI16, Oscillator, PLL1_N,
    PLL1_R, PROCESSOR_HZ, SETTING, SW_HSI16, SW_PLL1, TIMER_HZ, TIMER_PRESCALER, USART_KERNEL_HZ,
    USART1SEL_HSI16, VOSR_BOOSTEN, VOSR_BOOSTRDY, VOSR_VOS_RANGE1, VOSR_VOSRDY, flash_acr,
    kernel_clocks_on_hsi16, oscillator,
};
pub use controlled::{ControlledPin, Stop, StopWrite, controlled_pin, safe_state_stop};
pub use crc_unit::{
    CR_VALUE, CRC_INITIAL, CRC_POLYNOMIAL, FLASH_END, FLASH_START, UnitWrites, data_word, finish,
    in_flash, unit_writes,
};
pub use device_id::{UID_BASE, UID_BITS, UID_WORDS, device_id_of};
pub use icache::{CR_CACHEINV, CR_DISABLED, CR_EN, CR_ENABLED, CR_INVALIDATE, CR_WAYSEL, SR_BUSYF};
pub use identity::{
    CORTEX_M33, CPUID_MASK, DBGMCU_IDCODE, DEV_ID_MASK, DEV_ID_STM32U575_585, is_stm32u575_585,
};
pub use lines::{
    Edge, InterruptLine, falls, interrupt_line, line_bit, line_irq, pending_bits, port_selection,
    rises,
};
pub use locks::{CSLCKR_LOCKSAU, CSLCKR_LOCKSMPU, CSLCKR_LOCKSVTAIRCR, CSLCKR_VALUE, TZSC_CR_LCK};
pub use mechanisms::{FAULT_PATH_BOUND_US, SAFETY_MECHANISMS};
pub use nmi::{
    CIFR_CSSF, ECCR_ADDR_ECC, ECCR_BK_ECC, ECCR_SYSF_ECC, FLASH_SECURE_BASE, ONE_MBYTE,
    OPTR_DUALBANK, OPTR_SWAP_BANK, TWO_MBYTES, double_error_address, eccr_clear, flash_size_of,
    report_address,
};
pub use peripherals::{
    ClockEnables, ISOLATES_EACH_PIN, NO_TZSC, READ_ONLY_AREAS, SAFETY_TASK_AREAS, SECURABLE,
    TASK_PERIPHERAL_AREAS, TASK_PERIPHERALS, TaskPeripheral, TzscBits, clock_enables,
    is_peripheral_pin, pin_count, port_pins, reset_bits, task_peripheral, tzsc_privilege,
    with_card_detect, with_link, with_pins, with_vbus_detect,
};
pub use pins::{
    AlternateFunction, BoardPin, Candidate, OutputType, PORT_COUNT, Pin, Signal, board_pin,
    covers_each_signal,
};
#[cfg(all(target_os = "none", target_arch = "arm"))]
pub use prepare::sophron_prepare_memory;
pub use ram::{
    AHB1ENR_SRAM1EN, AHB2ENR1_OFFSET, AHB2ENR1_SRAM2EN_SRAM3EN, RCC_AHB1ENR, SRAM1, SRAM2, SRAM3,
    TESTED_RAM,
};
pub use reset::{READY_POLLS, ResetSteps, SLEEP_CLOCK_OFFSETS, SLEEP_CLOCKS_RESET, reset_sequence};
pub use restore::{PortState, level_word, restored};
pub use safe::STARTS_ROM_BOOTLOADER;
pub use selftest::{
    CRC_PART_BOUND_US, CRC_PART_BYTES, ECCR_ECCC, ECCR_ECCD, ECCR_ECCIE, ERRORS_BOUND_US,
    FLASH_ERRORS_STEP, SELF_TEST_STEPS, eccc_clear, no_corrected_error,
};
pub use supply::{
    SVMCR_IO2SV, SVMCR_IO2VMEN, SVMSR_VDDIO2RDY, VDDIO2_POLLS, is_vddio2_pin, uses_vddio2,
};
#[cfg(target_os = "none")]
pub use target::{Restarts, SafeOutputs, Stm32u5, enter_safe_state, reset, start_up};
