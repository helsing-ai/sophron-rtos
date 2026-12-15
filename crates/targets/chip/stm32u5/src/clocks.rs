// @relation(SPH-CHIP-U5-006, SPH-CHIP-U5-007, SPH-CHIP-U5-012, SPH-CHIP-U5-018, SPH-CHIP-U5-026, SPH-PORT-060, SPH-PORT-075, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The register values of the clock setting (SPH-CHIP-U5-006): 160 MHz through PLL1 from HSI16, at
//! voltage range 1 with the EPOD booster and 4 flash wait states. USART1 and I2C2 have HSI16 as
//! their kernel clock (SPH-CHIP-U5-018, SPH-CHIP-U5-026). Each field is from RM0456, chapters 7, 10
//! and 11.

/// The frequency of HSI16, the source of PLL1 and the kernel clock of USART1 and I2C2.
pub const HSI16_HZ: u32 = 16_000_000;
/// The processor clock: SYSCLK from output R of PLL1.
pub const PROCESSOR_HZ: u32 = 160_000_000;
/// The clock of TIM2: APB1 at the processor clock, because the AHB and APB1 prescalers are 1, so the
/// timer clock is not doubled (RM0456, section 11.4.15).
pub const TIMER_HZ: u32 = 160_000_000;
/// The prescaler of TIM2, minus one: [`TIMER_HZ`] divided by 160 is 1 MHz (SPH-CHIP-U5-007).
pub const TIMER_PRESCALER: u32 = 159;
/// The kernel clock of USART1: HSI16, which does not depend on PLL1 (SPH-CHIP-U5-018).
pub const USART_KERNEL_HZ: u32 = HSI16_HZ;
/// The kernel clock of I2C2: HSI16, which does not depend on PLL1, so the timing values of the I2C
/// driver are fixed values (SPH-CHIP-U5-026).
pub const I2C_KERNEL_HZ: u32 = HSI16_HZ;

/// RCC_PLL1CFGR.PLL1SRC = HSI16 (0b10), bits 1:0.
const PLL1SRC_HSI16: u32 = 0b10;
/// RCC_PLL1CFGR.PLL1RGE = 8 to 16 MHz (0b11), bits 3:2.
const PLL1RGE_8_TO_16_MHZ: u32 = 0b11 << 2;
/// RCC_PLL1CFGR.PLL1MBOOST = division by 2 (0b0001), bits 15:12: the EPOD booster clock is 8 MHz,
/// inside 4 to 16 MHz (RM0456, section 10.5.2).
const PLL1MBOOST_DIV2: u32 = 0b0001 << 12;
/// RCC_PLL1CFGR.PLL1REN, bit 18: output R, the system clock.
const PLL1REN: u32 = 1 << 18;
/// The multiplier PLL1N and the divider PLL1R. PLL1M is 1, so the VCO is 16 MHz times 20, 320 MHz,
/// inside 128 to 544 MHz (RM0456, table 115).
pub const PLL1_N: u32 = 20;
/// The divider of output R: 320 MHz divided by 2 is [`PROCESSOR_HZ`].
pub const PLL1_R: u32 = 2;
/// The divider of outputs P and Q, which stay disabled; the field holds a valid value.
const PLL1_PQ: u32 = 2;

/// PWR_VOSR.VOS = range 1 (0b11), bits 17:16.
pub const VOSR_VOS_RANGE1: u32 = 0b11 << 16;
/// PWR_VOSR.BOOSTEN, bit 18: the EPOD booster, necessary above 55 MHz (RM0456, section 10.5.2).
pub const VOSR_BOOSTEN: u32 = 1 << 18;
/// PWR_VOSR.VOSRDY, bit 15, and BOOSTRDY, bit 14.
pub const VOSR_VOSRDY: u32 = 1 << 15;
/// PWR_VOSR.BOOSTRDY, bit 14.
pub const VOSR_BOOSTRDY: u32 = 1 << 14;

/// FLASH_ACR.LATENCY, bits 3:0.
pub const ACR_LATENCY: u32 = 0xF;
/// FLASH_ACR.PRFTEN, bit 8, which stays clear (SPH-CHIP-U5-012).
pub const ACR_PRFTEN: u32 = 1 << 8;
/// Four wait states: HCLK up to 160 MHz in range 1 (RM0456, table 54).
pub const FLASH_LATENCY: u32 = 4;

/// RCC_CFGR1.SW and SWS: the system clock and its status, with the values for HSI16 and PLL1.
pub const CFGR1_SW: u32 = 0b11;
/// RCC_CFGR1.SWS, bits 3:2.
pub const CFGR1_SWS: u32 = 0b11 << 2;
/// RCC_CFGR1.SW = HSI16.
pub const SW_HSI16: u32 = 0b01;
/// RCC_CFGR1.SW = pll1_r_ck.
pub const SW_PLL1: u32 = 0b11;

/// RCC_CFGR2: HPRE, PPRE1 and PPRE2 at their value 0, division by 1, so that AHB, APB1 and APB2 run
/// at the processor clock. The bits of a clock disable stay clear.
pub const CFGR2_VALUE: u32 = 0;

/// RCC_CCIPR1.USART1SEL, bits 1:0, and its value for HSI16 (RM0456, section 11.8.46).
pub const CCIPR1_USART1SEL: u32 = 0b11;
/// RCC_CCIPR1.USART1SEL = HSI16.
pub const USART1SEL_HSI16: u32 = 0b10;
/// RCC_CCIPR1.I2C2SEL, bits 13:12 (RM0456, section 11.8.46).
pub const CCIPR1_I2C2SEL: u32 = 0b11 << 12;
/// RCC_CCIPR1.I2C2SEL = HSI16.
pub const I2C2SEL_HSI16: u32 = 0b10 << 12;

/// The register values of the clock setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockSetting {
    /// RCC_PLL1CFGR: HSI16 as the source, PLL1M = 1, the input range, the booster prescaler and
    /// output R enabled. PLL1FRACEN stays clear: the integer mode (RM0456, section 11.4.6).
    pub pll1cfgr: u32,
    /// RCC_PLL1DIVR: PLL1N and the dividers of PLL1, each field the value minus one.
    pub pll1divr: u32,
    /// PWR_VOSR: range 1 and the EPOD booster.
    pub vosr: u32,
    /// FLASH_ACR.LATENCY.
    pub latency: u32,
}

/// The clock setting of SPH-CHIP-U5-006.
pub const SETTING: ClockSetting = ClockSetting {
    // PLL1M = 0 gives division by 1.
    pll1cfgr: PLL1SRC_HSI16 | PLL1RGE_8_TO_16_MHZ | PLL1MBOOST_DIV2 | PLL1REN,
    pll1divr: PLL1_N.saturating_sub(1)
        | (PLL1_PQ.saturating_sub(1) << 9)
        | (PLL1_PQ.saturating_sub(1) << 16)
        | (PLL1_R.saturating_sub(1) << 24),
    vosr: VOSR_VOS_RANGE1 | VOSR_BOOSTEN,
    latency: FLASH_LATENCY,
};

/// Gives the value of FLASH_ACR from its value `acr` with 4 wait states and the prefetch off; each
/// other bit keeps its value (SPH-CHIP-U5-006, SPH-CHIP-U5-012).
pub const fn flash_acr(acr: u32) -> u32 {
    (acr & !(ACR_LATENCY | ACR_PRFTEN)) | FLASH_LATENCY
}

/// Gives the value of RCC_CCIPR1 from its value `ccipr1` with HSI16 as the kernel clock of USART1
/// and of I2C2; each other bit keeps its value (SPH-CHIP-U5-018, SPH-CHIP-U5-026).
pub const fn kernel_clocks_on_hsi16(ccipr1: u32) -> u32 {
    (ccipr1 & !(CCIPR1_USART1SEL | CCIPR1_I2C2SEL)) | USART1SEL_HSI16 | I2C2SEL_HSI16
}

/// The external oscillator of a board. The chip layer serves none: PLL1 runs from HSI16
/// (SPH-CHIP-U5-006), so no value of the type exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Oscillator {}

/// Gives the oscillator of a board declaration. The chip layer serves no external oscillator, so it
/// gives `None` for each one, and the build of a board that states one stops (SPH-CHIP-U5-006,
/// SPH-PORT-075, SPH-BLD-041).
pub const fn oscillator(_frequency_hz: u32, _mode: &str) -> Option<Oscillator> {
    None
}

#[cfg(test)]
mod tests;
