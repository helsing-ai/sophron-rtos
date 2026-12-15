// @relation(SPH-CHIP-L4-009, SPH-CHIP-L4-006, SPH-CHIP-L4-014, SPH-CHIP-L4-007, SPH-CHIP-L4-011, SPH-CHIP-L4-012, SPH-CHIP-L4-019, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The register areas of the STM32L431 that the chip layer reaches, and each register of the clock
//! setting, of the reset flags and of the identity. The compiler checks each register against the
//! areas (SPH-PORT-096). Each address, offset and bit is from RM0394 Rev 5.

use hs_sophron_register::{Register, RegisterAreas};

/// The register areas of the chip layer.
pub(crate) struct Areas;

// SAFETY: each area holds registers or read-only factory data, and no Rust allocation (RM0394,
// table 2 and sections 47.6.1 and 48.1):
// - 0x4000_0000 to 0x4000_03FF is TIM2 and 0x4000_7000 to 0x4000_73FF is PWR;
// - 0x4001_0000 to 0x4001_002F is SYSCFG and 0x4001_0400 to 0x4001_07FF is EXTI;
// - 0x4002_1000 to 0x4002_13FF is RCC and 0x4002_2000 to 0x4002_23FF is the flash interface;
// - 0x4800_0000 to 0x4800_1FFF holds GPIOA to GPIOH;
// - 0x1FFF_7590 to 0x1FFF_759B is the unique device ID, which the chip layer only reads;
// - 0xE004_2000 to 0xE004_2003 is DBGMCU_IDCODE, which the chip layer only reads.
#[allow(unsafe_code)]
unsafe impl RegisterAreas for Areas {
    const AREAS: &'static [core::ops::Range<usize>] = &[
        0x4000_0000..0x4000_0400,
        0x4000_7000..0x4000_7400,
        0x4001_0000..0x4001_0030,
        0x4001_0400..0x4001_0800,
        0x4002_1000..0x4002_1400,
        0x4002_2000..0x4002_2400,
        0x4800_0000..0x4800_2000,
        0x1FFF_7590..0x1FFF_759C,
        0xE004_2000..0xE004_2004,
    ];
}

/// Gives the word register at `BASE + OFFSET` (SPH-PORT-096).
pub(crate) const fn reg<const BASE: usize, const OFFSET: usize>() -> Register<u32> {
    Register::new::<Areas, BASE, OFFSET>()
}

/// The reset and clock control (RM0394, table 2).
pub(crate) const RCC: usize = 0x4002_1000;
/// RCC_CR (RM0394, section 6.4.1).
pub(crate) const RCC_CR: Register<u32> = reg::<RCC, 0x00>();
/// RCC_CFGR (RM0394, section 6.4.3).
pub(crate) const RCC_CFGR: Register<u32> = reg::<RCC, 0x08>();
/// RCC_PLLCFGR (RM0394, section 6.4.4).
pub(crate) const RCC_PLLCFGR: Register<u32> = reg::<RCC, 0x0C>();
/// RCC_APB1ENR1 (RM0394, section 6.4.18).
pub(crate) const RCC_APB1ENR1: Register<u32> = reg::<RCC, 0x58>();
/// RCC_BDCR (RM0394, section 6.4.28). The chip layer never writes it (SPH-CHIP-L4-015); the tests check
/// that no write reaches it.
#[cfg(test)]
pub(crate) const RCC_BDCR: Register<u32> = reg::<RCC, 0x90>();
/// RCC_CSR (RM0394, section 6.4.29).
pub(crate) const RCC_CSR: Register<u32> = reg::<RCC, 0x94>();

/// The power control (RM0394, table 2).
pub(crate) const PWR: usize = 0x4000_7000;
/// PWR_CR1 (RM0394, section 5.4.1).
pub(crate) const PWR_CR1: Register<u32> = reg::<PWR, 0x00>();
/// PWR_SR2 (RM0394, section 5.4.6).
pub(crate) const PWR_SR2: Register<u32> = reg::<PWR, 0x14>();

/// The flash interface (RM0394, table 2).
pub(crate) const FLASH: usize = 0x4002_2000;
/// FLASH_ACR (RM0394, section 3.7.1).
pub(crate) const FLASH_ACR: Register<u32> = reg::<FLASH, 0x00>();
