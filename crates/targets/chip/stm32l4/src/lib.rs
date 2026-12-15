// @relation(SPH-CHIP-L4-001, SPH-CHIP-L4-036, SPH-CHIP-L4-037, SPH-CHIP-L4-027, SPH-PORT-058, SPH-PORT-062, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The Sophron chip layer for the STM32L431, the STM32L433 and the emulated machine QEMU
//! `b-l475e-iot01a` (SPH-CHIP-L4-001). The crate is a QM crate.
//!
//! The chip layer starts from each state that earlier code, such as a bootloader, can leave: the
//! clocks, the interrupts and an independent watchdog (SPH-CHIP-L4-006). The reset handler puts the
//! controlled pins of the board in their inactive state first (SPH-CHIP-L4-005), checks the identity
//! of the chip (SPH-CHIP-L4-007), and sets SYSCLK to 80 MHz from the PLL on a 24 MHz crystal, or on
//! the HSI16 for a board that states no oscillator (SPH-CHIP-L4-009, SPH-CHIP-L4-010,
//! SPH-CHIP-L4-036). TIM2 counts up at 1 MHz and its compare channel 1 is the alarm
//! (SPH-CHIP-L4-016, SPH-CHIP-L4-017). The first 256 bytes of SRAM1 hold the bootloader records, which
//! the RAM test does not write (SPH-CHIP-L4-003). The chip layer claims no DMA isolation
//! (SPH-CHIP-L4-027).
//!
//! The values and the decisions are in host-tested modules; the register access is in the target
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
pub const CHIP_NAME: &str = "stm32l4";

/// The DMA isolation claim of the chip layer: the STM32L431 has no bus-level access controller, so
/// the chip layer claims none (SPH-PORT-062, SPH-CHIP-L4-027). The kernel build checks the claim against the board
/// declaration (SPH-BLD-046).
pub const DMA_ISOLATION: bool = false;

mod backup;
mod board;
mod bus;
mod clock;
mod clocks;
mod controlled;
mod identity;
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
mod ram;
mod registers;
mod reset;
mod reset_flags;
mod restore;
mod sleep_clocks;
#[cfg(target_os = "none")]
#[allow(unsafe_code, reason = "the register access of the target")]
mod target;
#[cfg(test)]
mod tests;

#[cfg(all(target_os = "none", target_arch = "arm"))]
pub use prepare::sophron_prepare_memory;
pub use ram::{
    BOOT_RECORDS, FIRST_READS, FIRST_WRITE, INSTANCE_BYTES, SRAM, SRAM2_ALIAS, TESTED_RAM,
    overlaps_boot_records,
};

pub use backup::{APB1ENR1_RTCAPBEN, CR1_DBP, open_backup_domain};
pub use board::{
    CRC_PART_BOUND_US, CRC_PART_BYTES, InterruptLine, Oscillator, SELF_TEST_STEPS,
    STARTS_ROM_BOOTLOADER, interrupt_line, oscillator, pll_source,
};
pub use bus::{Bus, wait_for};
pub use clock::{ALARM_IRQ, Clock, MAX_ALARM_US, alarm_compare, passed};
pub use clocks::{
    ACR_LATENCY, ACR_PRFTEN, ALL_CHECKS, APB1ENR1_PWREN, CFGR_HPRE, CFGR_PPRE1, CFGR_PPRE2,
    CFGR_SW, CFGR_SWS, CR_HSEBYP, CR_HSEON, CR_HSERDY, CR_HSION, CR_HSIRDY, CR_PLLON, CR_PLLRDY,
    CR_PLLSAI1ON, CR_PLLSAI1RDY, CR1_VOS, Checks, ClockFault, FLASH_LATENCY, HSE_HZ, HSE_POLLS,
    HSI16_HZ, HSI16_PLL_M, PLL_M, PLL_N, PLL_R, PLLCFGR_HSI16_VALUE, PLLCFGR_PLLREN, PLLCFGR_VALUE,
    PLLM_DIV2, PLLM_DIV3, PLLN_20, PLLR_DIV2, PLLSRC_HSE, PLLSRC_HSI16, PllSource, READY_POLLS,
    SR2_VOSF, SW_HSI16, SW_PLL, SWS_HSI16, SWS_PLL, SYSCLK_HZ, TIMER_HZ, TIMER_PRESCALER,
    VOS_RANGE1, configure_clocks, flash_acr, pllcfgr,
};
pub use controlled::{
    APB1RSTR1_CAN1RST, ControlledPin, NO_PULL, PULL_DOWN, PULL_UP, Stop, StopWrite, controlled_pin,
    inactive_word, safe_state_stop,
};
pub use identity::{
    CORTEX_M4, CPUID_MASK, DBGMCU_IDCODE, DEV_ID_MASK, DEV_ID_STM32L43X_44X, UID_BASE, UID_BITS,
    VREFINT_CAL, Variant, clock_checks, device_id_of, has_device_id, identity_holds, vrefint_of,
};
pub use mechanisms::{FAULT_PATH_BOUND_US, SAFETY_MECHANISMS};
pub use nmi::{
    CFGR2_SPF, CIFR_CSSF, ECCR_ADDR_ECC, ECCR_ECCC, ECCR_ECCD, ECCR_ECCIE, ECCR_SYSF_ECC,
    FLASH_BASE, eccr_clear, report_address,
};
pub use peripherals::{
    ADCSEL_SYSCLK, AHB1_DMA1, AHB2_ADC, APB1_CAN1, APB1_I2C1, APB1_USART2, APB2_USART1,
    CCIPR_ADCSEL, CCIPR_I2C1SEL, CCIPR_USART1SEL, CCIPR_USART2SEL, ClockEnables, I2C1SEL_HSI16,
    ISOLATES_EACH_PIN, KernelClock, NO_CLOCK, NO_KERNEL_CLOCK, READ_ONLY_AREAS, RestartAction,
    SAFETY_TASK_AREAS, TASK_PERIPHERAL_AREAS, TASK_PERIPHERALS, TaskPeripheral, USART_KERNEL_HZ,
    clock_enables, is_peripheral_pin, kernel_clocks, pin_count, port_clock, port_pins, reset_bits,
    restart_action, task_peripheral, with_card_detect, with_link, with_pins, with_vbus_detect,
};
pub use pins::{
    AlternateFunction, BoardPin, Candidate, GPIOA, GPIOB, GPIOC, GPIOH, OutputType, PACKAGE_PINS,
    PORT_COUNT, Pin, Signal, board_pin, covers_each_signal, on_package, port_of,
};
pub use reset::{ResetSteps, StartFault, reset_sequence};
pub use reset_flags::{
    CSR_BORRSTF, CSR_FLAGS, CSR_IWDGRSTF, CSR_LPWRRSTF, CSR_OBLRSTF, CSR_PINRSTF, CSR_RMVF,
    CSR_SFTRSTF, CSR_WWDGRSTF, clear_reset_flags,
};
pub use restore::{PortState, level_word, restored};
pub use sleep_clocks::{SLEEP_CLOCK_RESETS, restore_sleep_clocks};
#[cfg(target_os = "none")]
pub use target::{Restarts, SafeOutputs, Stm32l4, enter_safe_state, reset, start_up};
