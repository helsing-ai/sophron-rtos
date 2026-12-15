// @relation(SPH-DRV-STM32L4-030, SPH-DRV-STM32L4-034, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the divider of the baud rate generator.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::integer_division,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]
use super::{BaudRate, baud_rate};
use crate::ConfigError;

/// The kernel clock of the chip layer, 80 MHz, gives USARTDIV = 174 (0xAE) for 460 800 Bd: a baud
/// rate of 459 770 Bd, -0.2235 % (-2234 ppm, rounded toward zero). USART_BRR[3:0] = 0xE is not 0,
/// so RM0394 table 217 applies, with a tolerance of 3.33 %.
///
/// @relation(SPH-DRV-STM32L4-030, SPH-DRV-STM32L4-034, scope=function, role=Verifies)
#[test]
fn gives_divider_174_at_80_mhz_with_an_error_of_minus_0_22_percent() {
    let rate = baud_rate(80_000_000, 460_800).expect("80 MHz fits");
    assert_eq!(
        rate,
        BaudRate {
            divider: 0xAE,
            error_ppm: -2234,
        }
    );
    assert_ne!(rate.divider & 0xF, 0, "table 217, not table 216");
}

/// The row of RM0394 table 215 for 460.8 kBd at 72 MHz: BRR 0x9C, 461.54 kBd, 0.16 %.
///
/// @relation(SPH-DRV-STM32L4-034, scope=function, role=Verifies)
#[test]
fn agrees_with_table_215_at_72_mhz() {
    let rate = baud_rate(72_000_000, 460_800).expect("72 MHz fits");
    assert_eq!(rate.divider, 0x9C);
    assert_eq!(rate.error_ppm, 1602);
}

/// The examples of RM0394 section 39.5.4 with oversampling by 16: 9600 Bd at 8 MHz gives 0x341,
/// and 921.6 kBd at 48 MHz gives 0x34.
///
/// @relation(SPH-DRV-STM32L4-034, scope=function, role=Verifies)
#[test]
fn agrees_with_the_examples_of_section_39_5_4() {
    assert_eq!(
        baud_rate(8_000_000, 9_600).map(|rate| rate.divider),
        Ok(0x341)
    );
    assert_eq!(
        baud_rate(48_000_000, 921_600).map(|rate| rate.divider),
        Ok(0x34)
    );
}

/// Other kernel clocks: 48 MHz, and 16 MHz, the HSI16 (RCC_CCIPR.USART1SEL = 10).
///
/// @relation(SPH-DRV-STM32L4-034, scope=function, role=Verifies)
#[test]
fn rounds_to_the_nearest_divider_at_other_clocks() {
    assert_eq!(
        baud_rate(48_000_000, 460_800),
        Ok(BaudRate {
            divider: 104,
            error_ppm: 1602,
        })
    );
    assert_eq!(
        baud_rate(16_000_000, 460_800),
        Ok(BaudRate {
            divider: 35,
            error_ppm: -7936,
        })
    );
}

/// An error above 1 % is refused: 8 MHz gives 17, 470 588 Bd, +2.12 %.
///
/// @relation(SPH-DRV-STM32L4-034, scope=function, role=Verifies)
#[test]
fn refuses_an_error_above_one_percent() {
    assert_eq!(baud_rate(8_000_000, 460_800), Err(ConfigError::Baud));
}

/// The error limit is inclusive on both sides: 1 MBd from 16.16 MHz and from 15.84 MHz gives
/// USARTDIV 16 with an error of +1 % and -1 %. One more hertz of deviation is refused.
///
/// @relation(SPH-DRV-STM32L4-034, scope=function, role=Verifies)
#[test]
fn accepts_an_error_of_one_percent_and_refuses_more() {
    let fast = BaudRate {
        divider: 16,
        error_ppm: 10_000,
    };
    let slow = BaudRate {
        divider: 16,
        error_ppm: -10_000,
    };
    assert_eq!(baud_rate(16_160_000, 1_000_000), Ok(fast));
    assert_eq!(baud_rate(15_840_000, 1_000_000), Ok(slow));
    assert_eq!(baud_rate(16_160_001, 1_000_000), Err(ConfigError::Baud));
    assert_eq!(baud_rate(15_839_999, 1_000_000), Err(ConfigError::Baud));
}

/// USARTDIV below 16 or above 65 535 is refused, and a baud rate of 0.
///
/// @relation(SPH-DRV-STM32L4-034, scope=function, role=Verifies)
#[test]
fn refuses_a_divider_outside_16_to_65535_and_a_baud_rate_of_zero() {
    assert_eq!(baud_rate(4_000_000, 460_800), Err(ConfigError::Divider));
    assert_eq!(baud_rate(80_000_000, 1_000), Err(ConfigError::Divider));
    assert_eq!(baud_rate(80_000_000, 0), Err(ConfigError::Baud));
    assert_eq!(baud_rate(0, 460_800), Err(ConfigError::Divider));
    assert_eq!(baud_rate(65_535, 1).map(|rate| rate.divider), Ok(0xFFFF));
    assert_eq!(baud_rate(16, 1).map(|rate| rate.divider), Ok(16));
}
