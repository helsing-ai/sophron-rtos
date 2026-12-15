// @relation(SPH-CHIP-U5-006, SPH-CHIP-U5-007, SPH-CHIP-U5-012, SPH-CHIP-U5-018, SPH-CHIP-U5-026, SPH-PORT-075, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::float_arithmetic,
    reason = "test arithmetic"
)]
use super::*;

/// Gives the bits `shift` to `shift + width - 1` of `value`.
fn field(value: u32, shift: u32, width: u32) -> u32 {
    (value >> shift) & ((1 << width) - 1)
}

/// PLL1 takes HSI16 with PLL1M = 1, in the input range of 8 to 16 MHz and the integer mode, with the
/// booster clock inside 4 to 16 MHz and output R only (RM0456, sections 10.5.2 and 11.8.9).
/// @relation(SPH-CHIP-U5-006, scope=function, role=Verifies)
#[test]
fn pll1_takes_hsi16_undivided() {
    let cfgr = SETTING.pll1cfgr;
    assert_eq!(field(cfgr, 0, 2), 0b10, "PLL1SRC = HSI16");
    assert_eq!(field(cfgr, 2, 2), 0b11, "PLL1RGE = 8 to 16 MHz");
    assert_eq!(field(cfgr, 4, 1), 0, "PLL1FRACEN clear: the integer mode");
    assert_eq!(field(cfgr, 8, 4), 0, "PLL1M = 1");
    let boost = 2 * field(cfgr, 12, 4);
    assert_eq!(boost, 2, "PLL1MBOOST divides by 2");
    assert!((4_000_000..=16_000_000).contains(&(HSI16_HZ / boost)));
    assert_eq!(field(cfgr, 16, 3), 0b100, "output R only");
}

/// PLL1N = 20 and PLL1R = 2 give 160 MHz from 16 MHz, with the VCO inside 128 to 544 MHz (RM0456,
/// table 115).
/// @relation(SPH-CHIP-U5-006, scope=function, role=Verifies)
#[test]
fn pll1_gives_160_mhz() {
    let divr = SETTING.pll1divr;
    let n = field(divr, 0, 9) + 1;
    let r = field(divr, 24, 7) + 1;
    assert_eq!((n, r), (20, 2));
    let vco = HSI16_HZ * n;
    assert!((128_000_000..=544_000_000).contains(&vco), "the VCO");
    assert_eq!(vco / r, PROCESSOR_HZ);
    assert_eq!(field(divr, 9, 7) + 1, 2, "PLL1P holds a valid divider");
    assert_eq!(field(divr, 16, 7) + 1, 2, "PLL1Q holds a valid divider");
}

/// Range 1 with the booster, and 4 wait states, the highest clock of range 1 (RM0456, table 54).
/// @relation(SPH-CHIP-U5-006, scope=function, role=Verifies)
#[test]
fn range_1_with_the_booster_and_4_wait_states() {
    assert_eq!(field(SETTING.vosr, 16, 2), 0b11, "VOS = range 1");
    assert_eq!(SETTING.vosr & VOSR_BOOSTEN, VOSR_BOOSTEN);
    assert_eq!(SETTING.latency, 4);
    const { assert!(PROCESSOR_HZ <= 160_000_000) };
    assert_eq!((VOSR_VOSRDY, VOSR_BOOSTRDY), (1 << 15, 1 << 14));
}

/// The wait states are written and the prefetch stays off; each other bit of FLASH_ACR keeps its
/// value (SPH-CHIP-U5-012).
/// @relation(SPH-CHIP-U5-006, SPH-CHIP-U5-012, scope=function, role=Verifies)
#[test]
fn the_flash_has_4_wait_states_and_no_prefetch() {
    for before in [0, ACR_PRFTEN, 0xF, 1 << 14 | 1 << 11, u32::MAX] {
        let after = flash_acr(before);
        assert_eq!(after & ACR_LATENCY, 4, "from 0x{before:x}");
        assert_eq!(after & ACR_PRFTEN, 0, "from 0x{before:x}");
        let others = !(ACR_LATENCY | ACR_PRFTEN);
        assert_eq!(after & others, before & others, "from 0x{before:x}");
    }
}

/// The system clock is PLL1 at its end, and HSI16 while PLL1 changes (RM0456, section 11.8.6).
/// @relation(SPH-CHIP-U5-006, scope=function, role=Verifies)
#[test]
fn the_switch_values_select_hsi16_and_pll1() {
    assert_eq!(SW_HSI16, 0b01);
    assert_eq!(SW_PLL1, 0b11);
    assert_eq!(CFGR1_SWS, CFGR1_SW << 2);
    assert_eq!(CFGR2_VALUE, 0, "AHB, APB1 and APB2 undivided");
}

/// TIM2 counts at 1 MHz: APB1 is undivided, so the timer clock is the processor clock.
/// @relation(SPH-CHIP-U5-007, scope=function, role=Verifies)
#[test]
fn tim2_counts_at_1_mhz() {
    assert_eq!(TIMER_HZ, PROCESSOR_HZ);
    assert_eq!(TIMER_HZ / (TIMER_PRESCALER + 1), 1_000_000);
}

/// USART1 runs from HSI16, so BRR = 139 gives 115 108 baud, 0.08 % low, whatever PLL1 does.
/// @relation(SPH-CHIP-U5-018, scope=function, role=Verifies)
#[test]
fn usart1_runs_from_hsi16() {
    for before in [0, 0b01, 0b11, u32::MAX] {
        assert_eq!(kernel_clocks_on_hsi16(before) & CCIPR1_USART1SEL, 0b10);
    }
    let brr = (USART_KERNEL_HZ + 115_200 / 2) / 115_200;
    assert_eq!(brr, 139);
    let baud = USART_KERNEL_HZ / brr;
    let error = 1.0 - f64::from(baud) / 115_200.0;
    assert!((0.0..0.001).contains(&error), "{baud} baud");
}

/// I2C2 runs from HSI16, and USART1 too; each other field of RCC_CCIPR1 keeps its value. 16 MHz is
/// above the lowest kernel clock of Standard mode and of Fast mode of ES0499, section 2.20.1.
/// @relation(SPH-CHIP-U5-026, SPH-CHIP-U5-018, scope=function, role=Verifies)
#[test]
fn i2c2_and_usart1_run_from_hsi16() {
    for before in [0, 0b01, 0b11 << 12, u32::MAX] {
        let after = kernel_clocks_on_hsi16(before);
        assert_eq!(after & CCIPR1_I2C2SEL, 0b10 << 12);
        assert_eq!(after & CCIPR1_USART1SEL, 0b10);
        let others = !(CCIPR1_I2C2SEL | CCIPR1_USART1SEL);
        assert_eq!(after & others, before & others);
    }
    const { assert!(I2C_KERNEL_HZ >= 10_000_000) };
}

/// The chip layer serves no external oscillator, in each mode (SPH-CHIP-U5-006, SPH-PORT-075).
/// @relation(SPH-CHIP-U5-006, SPH-PORT-075, scope=function, role=Verifies)
#[test]
fn no_external_oscillator_is_served() {
    for (frequency_hz, mode) in [(16_000_000, "crystal"), (8_000_000, "external"), (0, "")] {
        assert_eq!(
            oscillator(frequency_hz, mode),
            None,
            "{frequency_hz} {mode}"
        );
    }
}
