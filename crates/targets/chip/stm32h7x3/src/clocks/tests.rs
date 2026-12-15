// @relation(SPH-CHIP-H7-004, SPH-CHIP-H7-005, SPH-CHIP-H7-017, SPH-CHIP-H7-018, SPH-CHIP-H7-019, SPH-PORT-060, SPH-PORT-075, SPH-CHIP-H7-030, SPH-CHIP-H7-041, SPH-CHIP-H7-051, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::expect_used,
    reason = "test arithmetic"
)]
use super::*;

/// The oscillators of the boards of the chip: the 8 MHz external clock of the NUCLEO-H753ZI and a
/// 24 MHz crystal.
fn nucleo() -> Oscillator {
    oscillator(8_000_000, "external").expect("an 8 MHz external clock")
}

fn crystal() -> Oscillator {
    oscillator(24_000_000, "crystal").expect("a 24 MHz crystal")
}

/// @relation(SPH-CHIP-H7-019, SPH-PORT-075, scope=function, role=Verifies)
#[test]
fn an_8_mhz_external_clock_gives_an_input_of_4_mhz() {
    let oscillator = nucleo();
    assert!(oscillator.bypass);
    assert_eq!(oscillator.input_divider, 2);
    assert_eq!(oscillator.multiplier, 240);
}

/// @relation(SPH-CHIP-H7-019, SPH-PORT-075, scope=function, role=Verifies)
#[test]
fn a_24_mhz_crystal_gives_an_input_of_6_mhz() {
    let oscillator = crystal();
    assert!(!oscillator.bypass);
    assert_eq!(oscillator.input_divider, 4);
    assert_eq!(oscillator.multiplier, 160);
}

/// @relation(SPH-CHIP-H7-019, scope=function, role=Verifies)
#[test]
fn the_input_of_pll1_is_in_its_range_and_the_vco_is_960_mhz_for_each_served_frequency() {
    for mode in ["crystal", "external"] {
        for megahertz in 1..=60 {
            let frequency = megahertz * 1_000_000;
            let Some(oscillator) = oscillator(frequency, mode) else {
                continue;
            };
            assert_eq!(frequency % oscillator.input_divider, 0, "{frequency}");
            let input = frequency / oscillator.input_divider;
            assert!(
                (4_000_000..8_000_000).contains(&input),
                "{frequency}: {input}"
            );
            assert_eq!(input * oscillator.multiplier, VCO_HZ, "{frequency}");
            assert!(oscillator.input_divider <= 63);
        }
    }
}

/// @relation(SPH-CHIP-H7-019, scope=function, role=Verifies)
#[test]
fn the_smallest_input_divider_is_chosen() {
    let twelve = oscillator(12_000_000, "crystal").expect("12 MHz");
    assert_eq!((twelve.input_divider, twelve.multiplier), (2, 160));
    let twenty_five = oscillator(25_000_000, "crystal").expect("25 MHz");
    assert_eq!(
        (twenty_five.input_divider, twenty_five.multiplier),
        (5, 192)
    );
}

/// @relation(SPH-CHIP-H7-019, SPH-PORT-075, scope=function, role=Verifies)
#[test]
fn a_frequency_outside_the_range_of_its_mode_is_refused() {
    assert_eq!(oscillator(3_000_000, "crystal"), None);
    assert_eq!(oscillator(3_000_000, "external"), None);
    assert_eq!(oscillator(50_000_000, "crystal"), None, "above 48 MHz");
    let fifty = oscillator(50_000_000, "external").expect("50 MHz is an external clock");
    assert_eq!(fifty.input_divider, 10);
    assert_eq!(oscillator(52_000_000, "external"), None, "above 50 MHz");
}

/// @relation(SPH-CHIP-H7-019, SPH-PORT-075, scope=function, role=Verifies)
#[test]
fn a_frequency_with_no_input_divider_and_an_unknown_mode_are_refused() {
    assert_eq!(oscillator(4_100_000, "external"), None, "no whole divider");
    assert_eq!(oscillator(8_000_000, "ceramic"), None);
    assert_eq!(oscillator(8_000_000, ""), None);
}

/// @relation(SPH-CHIP-H7-004, SPH-PORT-060, scope=function, role=Verifies)
#[test]
fn pll1_gives_the_processor_clock() {
    assert_eq!(VCO_HZ / PLL_P_DIVIDER, PROCESSOR_HZ);
}

/// @relation(SPH-CHIP-H7-004, SPH-CHIP-H7-019, SPH-PORT-060, scope=function, role=Verifies)
#[test]
fn the_pll1_registers_hold_the_dividers_of_the_oscillator() {
    for oscillator in [nucleo(), crystal()] {
        let values = setting(&oscillator);
        assert_eq!(values.pllckselr & 0b11, 0b10, "PLLSRC = HSE");
        assert_eq!((values.pllckselr >> 4) & 0x3F, oscillator.input_divider);
        assert_eq!((values.pll1divr & 0x1FF) + 1, oscillator.multiplier);
        assert_eq!(((values.pll1divr >> 9) & 0x7F) + 1, PLL_P_DIVIDER);
        assert_eq!((values.pllcfgr >> 2) & 0b11, 0b10, "PLL1RGE = 4 to 8 MHz");
        assert_eq!((values.pllcfgr >> 1) & 1, 0, "the wide VCO");
    }
}

/// @relation(SPH-CHIP-H7-004, SPH-PORT-060, scope=function, role=Verifies)
#[test]
fn the_timer_prescaler_gives_one_megahertz() {
    assert_eq!(TIMER_HZ / (TIMER_PRESCALER + 1), 1_000_000);
    assert_eq!(setting(&nucleo()).timer_prescaler, TIMER_PRESCALER);
}

/// @relation(SPH-CHIP-H7-004, SPH-PORT-060, scope=function, role=Verifies)
#[test]
fn the_bus_clocks_are_in_range_at_voltage_scale_0() {
    let ahb = PROCESSOR_HZ / 2;
    assert!(ahb <= 240_000_000, "AHB {ahb}");
    let apb = ahb / 2;
    assert!(apb <= 120_000_000, "APB {apb}");
    assert_eq!(apb * 2, TIMER_HZ);
}

/// @relation(SPH-CHIP-H7-005, scope=function, role=Verifies)
#[test]
fn the_serial_buses_use_the_internal_oscillator() {
    let values = setting(&nucleo());
    assert_eq!((values.per_clock >> 28) & 0b11, 0, "per_ck is hsi_ker_ck");
    assert_eq!(
        (values.spi_clock >> 12) & 0b111,
        0b100,
        "SPI1 to SPI3 use per_ck"
    );
    assert_eq!(
        (values.i2c_clock >> 12) & 0b11,
        0b10,
        "I2C1 to I2C3 use hsi_ker_ck"
    );
    assert_eq!(SERIAL_BUS_KERNEL_HZ, USART_KERNEL_HZ);
}

/// @relation(SPH-CHIP-H7-051, scope=function, role=Verifies)
#[test]
fn i2c4_uses_the_kernel_clock_of_the_other_i2c_instances() {
    let values = setting(&nucleo());
    assert_eq!(
        (values.i2c4_clock >> 8) & 0b11,
        (values.i2c_clock >> 12) & 0b11,
        "I2C4SEL selects the source of I2C123SEL"
    );
    assert_eq!((values.i2c4_clock >> 8) & 0b11, 0b10, "hsi_ker_ck");
    assert_eq!(values.i2c4_clock & !(0b11 << 8), 0, "no other field");
}

/// @relation(SPH-CHIP-H7-017, scope=function, role=Verifies)
#[test]
fn pll1_q_gives_the_sdmmc_kernel_clock_inside_its_limit() {
    let values = setting(&crystal());
    assert_eq!(((values.pll1divr >> 16) & 0x7F) + 1, PLL_Q_DIVIDER);
    assert_eq!(VCO_HZ / PLL_Q_DIVIDER, SDMMC_KERNEL_HZ);
    // The limit at voltage scale 0, and a duty cycle of 50 %.
    const { assert!(SDMMC_KERNEL_HZ <= 250_000_000) };
    const { assert!(PLL_Q_DIVIDER.is_multiple_of(2)) };
}

/// @relation(SPH-CHIP-H7-030, scope=function, role=Verifies)
#[test]
fn the_bus_clock_is_the_processor_clock_divided_by_hpre() {
    let values = setting(&nucleo());
    // RCC_D1CFGR.HPRE = 0b1000 divides by 2 (RM0433 section 8.7.8).
    assert_eq!(values.d1cfgr & 0b1111, 0b1000);
    assert_eq!(AHB_HZ, PROCESSOR_HZ / 2);
}

/// @relation(SPH-CHIP-H7-041, scope=function, role=Verifies)
#[test]
fn fdcan_runs_from_the_oscillator_of_the_board() {
    assert_eq!(setting(&nucleo()).fdcan_clock, 0, "FDCANSEL = hse_ck");
    assert_eq!(setting(&crystal()).fdcan_clock, 0, "FDCANSEL = hse_ck");
    assert_eq!(fdcan_kernel_hz(&nucleo()), 8_000_000);
    assert_eq!(fdcan_kernel_hz(&crystal()), 24_000_000);
}
