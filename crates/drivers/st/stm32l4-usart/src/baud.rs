// @relation(SPH-DRV-STM32L4-030, SPH-DRV-STM32L4-034, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The divider of the baud rate generator with oversampling by 16 (RM0394, section 39.5.4):
//! baud = fCK / USARTDIV, and USART_BRR holds USARTDIV.

use crate::ConfigError;

/// The smallest USARTDIV (RM0394, section 39.5.4).
pub const MIN_DIVIDER: u64 = 16;
/// The largest USARTDIV: USART_BRR holds 16 bits (RM0394, section 39.8.4).
pub const MAX_DIVIDER: u64 = 0xFFFF;
/// The largest error of the baud rate that the driver accepts, in percent (SPH-DRV-STM32L4-034).
/// The receiver tolerates 3.33 % with 8 data bits, oversampling by 16, ONEBIT = 0 and the low four
/// bits of USART_BRR not 0 (RM0394, section 39.5.5, table 217). The rest is for the transmitter and
/// the line.
pub const MAX_ERROR_PERCENT: u64 = 1;
/// The number of parts per million in one.
const PPM: i64 = 1_000_000;

/// The divider of a baud rate and its error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BaudRate {
    /// USARTDIV, the value of USART_BRR.
    pub divider: u16,
    /// The error of fCK / USARTDIV against the requested baud rate, in parts per million, rounded
    /// toward zero. A positive error is a fast baud rate.
    pub error_ppm: i32,
}

/// Gives the divider of `baud` from a kernel clock of `kernel_clock_hz`: fCK / baud rounded to the
/// nearest integer. Refuses a baud rate of 0 or with an error above [`MAX_ERROR_PERCENT`], and a
/// divider outside [`MIN_DIVIDER`] to [`MAX_DIVIDER`] (SPH-DRV-STM32L4-034).
pub fn baud_rate(kernel_clock_hz: u32, baud: u32) -> Result<BaudRate, ConfigError> {
    let clock = u64::from(kernel_clock_hz);
    let rate = u64::from(baud);
    let rounded = clock.saturating_add(rate >> 1);
    let Some(divider) = rounded.checked_div(rate) else {
        return Err(ConfigError::Baud);
    };
    if divider < MIN_DIVIDER {
        return Err(ConfigError::Divider);
    }
    let Ok(register) = u16::try_from(divider) else {
        return Err(ConfigError::Divider);
    };
    let nominal = divider.saturating_mul(rate);
    let deviation = clock.abs_diff(nominal);
    if deviation.saturating_mul(100) > nominal.saturating_mul(MAX_ERROR_PERCENT) {
        return Err(ConfigError::Baud);
    }
    Ok(BaudRate {
        divider: register,
        error_ppm: error_ppm(clock, nominal),
    })
}

/// Gives (clock - nominal) / nominal in parts per million, rounded toward zero. The caller has
/// checked that the error is at most one percent, so the value fits.
fn error_ppm(clock: u64, nominal: u64) -> i32 {
    let clock = i64::try_from(clock).unwrap_or(i64::MAX);
    let nominal = i64::try_from(nominal).unwrap_or(i64::MAX);
    let scaled = clock.saturating_sub(nominal).saturating_mul(PPM);
    let ppm = scaled.checked_div(nominal).unwrap_or(0);
    i32::try_from(ppm).unwrap_or(0)
}

#[cfg(test)]
mod tests;
