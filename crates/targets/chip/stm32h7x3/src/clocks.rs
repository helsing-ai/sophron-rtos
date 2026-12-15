// @relation(SPH-CHIP-H7-004, SPH-CHIP-H7-005, SPH-CHIP-H7-018, SPH-CHIP-H7-019, SPH-PORT-060, SPH-PORT-075, SPH-CHIP-H7-030, SPH-CHIP-H7-041, SPH-CHIP-H7-051, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The register values of the clock setting (SPH-CHIP-H7-004): 480 MHz through PLL1 from the HSE
//! oscillator that the board declares (SPH-CHIP-H7-018, SPH-CHIP-H7-019), at voltage scale 0. The
//! serial buses have a kernel clock from the internal oscillator (SPH-CHIP-H7-005). Each field is
//! from RM0433.

/// The processor clock.
pub const PROCESSOR_HZ: u32 = 480_000_000;
/// The bus clock `rcc_hclk1` of the AHB peripherals: the processor clock divided by 2 (HPRE). A driver
/// of an AHB peripheral computes its dividers from it, for example the MDC divider of the Ethernet
/// MAC (SPH-CHIP-H7-030).
pub const AHB_HZ: u32 = 240_000_000;
/// The clock of TIM2: APB1 at 120 MHz, doubled for the timers because the APB1 prescaler is not 1.
pub const TIMER_HZ: u32 = 240_000_000;
/// The kernel clock of USART2 to USART8: the internal 64 MHz oscillator, which does not depend on
/// PLL1.
pub const USART_KERNEL_HZ: u32 = 64_000_000;
/// The kernel clock of SPI1 to SPI3 and I2C1 to I2C4: the internal 64 MHz oscillator, which does not
/// depend on PLL1 (SPH-CHIP-H7-005, SPH-CHIP-H7-051).
pub const SERIAL_BUS_KERNEL_HZ: u32 = 64_000_000;

/// Gives the kernel clock of FDCAN: the HSE oscillator of the board, which RCC_D2CCIP1R.FDCANSEL = 00
/// selects (SPH-CHIP-H7-041). FDCAN has no source in the internal oscillators, so the CAN bit rate has
/// the accuracy of the oscillator of the board.
pub const fn fdcan_kernel_hz(oscillator: &Oscillator) -> u32 {
    oscillator.frequency_hz
}

/// The register values of the clock setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockSetting {
    /// RCC_PLLCKSELR: PLL1 from HSE, with the input divider of the oscillator.
    pub pllckselr: u32,
    /// RCC_PLLCFGR: the input range of PLL1, the wide VCO, and outputs P, Q and R enabled.
    pub pllcfgr: u32,
    /// RCC_PLL1DIVR: the multiplier and the output dividers of PLL1.
    pub pll1divr: u32,
    /// FLASH_ACR: the wait states and the programming delay.
    pub flash_acr: u32,
    /// RCC_D1CFGR: the AHB and APB3 prescalers.
    pub d1cfgr: u32,
    /// RCC_D2CFGR: the APB1 and APB2 prescalers.
    pub d2cfgr: u32,
    /// RCC_D3CFGR: the APB4 prescaler.
    pub d3cfgr: u32,
    /// RCC_D2CCIP2R bits 0 to 2: the kernel clock of USART2 to USART8.
    pub usart_clock: u32,
    /// TIM2_PSC: the prescaler that gives 1 MHz from [`TIMER_HZ`].
    pub timer_prescaler: u32,
    /// RCC_D1CCIPR bits 28 and 29: the source of per_ck.
    pub per_clock: u32,
    /// RCC_D2CCIP1R bits 12 to 14: the kernel clock of SPI1 to SPI3.
    pub spi_clock: u32,
    /// RCC_D2CCIP2R bits 12 and 13: the kernel clock of I2C1 to I2C3.
    pub i2c_clock: u32,
    /// RCC_D3CCIPR bits 8 and 9: the kernel clock of I2C4.
    pub i2c4_clock: u32,
    /// RCC_D2CCIP1R bits 28 and 29: the kernel clock of FDCAN (SPH-CHIP-H7-041).
    pub fdcan_clock: u32,
}

/// The VCO of PLL1: 960 MHz, the highest of the wide VCO range at voltage scale 0
/// (SPH-CHIP-H7-019).
pub const VCO_HZ: u32 = 960_000_000;
/// The divider of output P: the processor clock.
pub const PLL_P_DIVIDER: u32 = 2;
/// The divider of output Q: the kernel clock of SDMMC1, 240 MHz, inside its 250 MHz at voltage scale
/// 0, with a duty cycle of 50 % (RM0433, table 60; SPH-CHIP-H7-017).
pub const PLL_Q_DIVIDER: u32 = 4;
/// The kernel clock of SDMMC1: output Q of PLL1, which RCC_D1CCIPR.SDMMCSEL selects after reset.
pub const SDMMC_KERNEL_HZ: u32 = 240_000_000;
/// The prescaler of TIM2, minus one: [`TIMER_HZ`] divided by 240 is 1 MHz.
pub const TIMER_PRESCALER: u32 = 239;
/// The lowest input of PLL1 in the range PLL1RGE = 0b10.
const PLL_INPUT_MIN_HZ: u32 = 4_000_000;
/// The input of PLL1 stays below this frequency: RM0433 does not state which range holds 8 MHz.
const PLL_INPUT_LIMIT_HZ: u32 = 8_000_000;
/// The largest input divider DIVM1.
const MAX_INPUT_DIVIDER: u32 = 63;
/// The range of an HSE crystal, DS12117 table 33.
const CRYSTAL_RANGE_HZ: (u32, u32) = (4_000_000, 48_000_000);
/// The range of an external clock on OSC_IN in bypass mode, DS12117 table 31.
const EXTERNAL_RANGE_HZ: (u32, u32) = (4_000_000, 50_000_000);

/// The HSE oscillator of a board, with the PLL1 values that the chip layer derives from it
/// (SPH-PORT-075, SPH-CHIP-H7-018, SPH-CHIP-H7-019).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Oscillator {
    /// The frequency in hertz.
    pub frequency_hz: u32,
    /// True for an external clock on OSC_IN, which needs the bypass mode of HSE.
    pub bypass: bool,
    /// The input divider DIVM1.
    pub input_divider: u32,
    /// The multiplier DIVN1, which gives [`VCO_HZ`].
    pub multiplier: u32,
}

/// Gives the oscillator of a board declaration, or `None` when the chip layer does not serve it: a
/// mode other than `crystal` or `external`, a frequency outside the range of the mode, or a
/// frequency that gives PLL1 no input divider (SPH-CHIP-H7-019, SPH-BLD-041).
pub const fn oscillator(frequency_hz: u32, mode: &str) -> Option<Oscillator> {
    let (range, bypass) = if hs_sophron_shim_core::same_name(mode, "crystal") {
        (CRYSTAL_RANGE_HZ, false)
    } else if hs_sophron_shim_core::same_name(mode, "external") {
        (EXTERNAL_RANGE_HZ, true)
    } else {
        return None;
    };
    if frequency_hz < range.0 || frequency_hz > range.1 {
        return None;
    }
    let Some((input_divider, multiplier)) = pll1_dividers(frequency_hz) else {
        return None;
    };
    Some(Oscillator {
        frequency_hz,
        bypass,
        input_divider,
        multiplier,
    })
}

/// Gives the smallest DIVM1 whose input of PLL1 divides the HSE frequency and [`VCO_HZ`] with no
/// remainder, and is at least 4 MHz and below 8 MHz, with the DIVN1 that gives [`VCO_HZ`].
const fn pll1_dividers(frequency_hz: u32) -> Option<(u32, u32)> {
    let mut divider: u32 = 1;
    // HA-ALLOW(HA-BOUNDED-LOOP): at most MAX_INPUT_DIVIDER passes.
    while divider <= MAX_INPUT_DIVIDER {
        if let Some(found) = dividers_for(frequency_hz, divider) {
            return Some(found);
        }
        divider = divider.saturating_add(1);
    }
    None
}

/// Gives DIVM1 and DIVN1 when `divider` gives a valid input of PLL1 from `frequency_hz`.
const fn dividers_for(frequency_hz: u32, divider: u32) -> Option<(u32, u32)> {
    let (Some(0), Some(input)) = (
        frequency_hz.checked_rem(divider),
        frequency_hz.checked_div(divider),
    ) else {
        return None;
    };
    let in_range = input >= PLL_INPUT_MIN_HZ && input < PLL_INPUT_LIMIT_HZ;
    let (Some(0), Some(multiplier)) = (VCO_HZ.checked_rem(input), VCO_HZ.checked_div(input)) else {
        return None;
    };
    if !in_range {
        return None;
    }
    Some((divider, multiplier))
}

/// Gives the register values of the clock setting for the HSE oscillator `oscillator`.
pub const fn setting(oscillator: &Oscillator) -> ClockSetting {
    ClockSetting {
        // PLLSRC = HSE (0b10), DIVM1 from the oscillator.
        pllckselr: 0b10 | (oscillator.input_divider << 4),
        // PLL1RGE = 4 to 8 MHz (0b10), PLL1VCOSEL = wide (0), DIVP1EN, DIVQ1EN, DIVR1EN.
        pllcfgr: (0b10 << 2) | (1 << 16) | (1 << 17) | (1 << 18),
        // Each field holds its value minus one: DIVN1 from the oscillator, DIVP1 = PLL_P_DIVIDER,
        // DIVQ1 = PLL_Q_DIVIDER and DIVR1 = 2.
        pll1divr: oscillator.multiplier.saturating_sub(1) | (1 << 9) | (3 << 16) | (1 << 24),
        // LATENCY = 4, WRHIGHFREQ = 2: an AXI clock of 240 MHz at voltage scale 0.
        flash_acr: 4 | (2 << 4),
        // HPRE = divided by 2 (0b1000), D1PPRE = divided by 2 (0b100).
        d1cfgr: 0b1000 | (0b100 << 4),
        // D2PPRE1 and D2PPRE2 = divided by 2.
        d2cfgr: (0b100 << 4) | (0b100 << 8),
        // D3PPRE = divided by 2.
        d3cfgr: 0b100 << 4,
        // USART234578SEL = hsi_ker_ck (0b011).
        usart_clock: 0b011,
        timer_prescaler: TIMER_PRESCALER,
        // CKPERSEL = hsi_ker_ck (0b00).
        per_clock: 0,
        // SPI123SEL = per_ck (0b100).
        spi_clock: 0b100 << 12,
        // I2C123SEL = hsi_ker_ck (0b10).
        i2c_clock: 0b10 << 12,
        // I2C4SEL = hsi_ker_ck (0b10), the source of I2C123SEL (SPH-CHIP-H7-051).
        i2c4_clock: 0b10 << 8,
        // FDCANSEL = hse_ck (0b00).
        fdcan_clock: 0,
    }
}

#[cfg(test)]
mod tests;
