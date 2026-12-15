// @relation(SPH-LIB-DEV-074, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The test reference of the data sheet formulas in `f64`, and the golden coefficient words that
//! the tests of each module share.

use crate::auav::{Coefficients, DifferentialRange};

/// One conventional inch of water in pascals, in `f64` (NIST SP 811, Appendix B.8): 0.0254 m of
/// water at 1000 kg/m³ under 9.80665 m/s².
pub const INCH_OF_WATER_F64: f64 = 0.0254 * 1000.0 * 9.80665;

/// The golden coefficient words, in the order of table 2 (page 10). Each coefficient
/// has a magnitude of 0.1 or less, the signs differ, and each 8-bit coefficient is not zero, so
/// that each term of the compensation acts.
pub const GOLDEN_WORDS: [u16; 10] = [
    0x0147, 0xAE14, // A = +0.010
    0xFF5C, 0x28F6, // B = -0.005
    0x0041, 0x8937, // C = +0.002
    0xFFEF, 0x9DB2, // D = -0.0005
    0x19D8, // TC50H = +25, TC50L = -40
    0x003C, // Es = +60
];

/// Fail the test when `actual` is farther than `tolerance` from `expected`.
pub fn assert_near(actual: f64, expected: f64, tolerance: f64, what: &str) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{what}: {actual} is not within {tolerance} of {expected}"
    );
}

/// The coefficients of [`GOLDEN_WORDS`].
pub fn golden_coefficients() -> Coefficients {
    Coefficients::from_words(&GOLDEN_WORDS)
}

/// The compensated pressure in counts, in `f64`, from equations (2) to (4) and the code of
/// pages 13 to 16, written again as the test reference.
pub fn reference_pcomp(c: &Coefficients, raw_pressure: u32, raw_temperature: u32) -> f64 {
    let a = f64::from(c.a) / f64::from(0x7FFF_FFFF_u32);
    let b = f64::from(c.b) / f64::from(0x7FFF_FFFF_u32);
    let cc = f64::from(c.c) / f64::from(0x7FFF_FFFF_u32);
    let d = f64::from(c.d) / f64::from(0x7FFF_FFFF_u32);
    let es = f64::from(c.es) / 127.0;
    let p_out = (f64::from(raw_pressure) - f64::from(0x80_0000_u32)) / f64::from(0x7F_FFFF_u32);
    let p_corr = p_out + a * p_out.powi(3) + b * p_out.powi(2) + cc * p_out + d;
    let t_diff = f64::from(raw_temperature) - 7_576_807.0;
    let tc50_raw = if t_diff > 0.0 { c.tc50h } else { c.tc50l };
    let tc50 = f64::from(tc50_raw) / 127.0 / (100.0 * 100.0 * 167_772.2);
    let p_nfso = (p_corr + 1.0) / 2.0;
    let tc_adj = (1.0 - es * 2.5 * (0.5 - p_nfso).abs()) * t_diff * tc50;
    (p_nfso - tc_adj) * f64::from(0xFF_FFFF_u32)
}

/// The range of each standard part in inches of water, as page 2 prints it. The
/// `match` has no wildcard, so a new range does not compile until the test reference names it.
pub fn nominal_inches(range: DifferentialRange) -> f64 {
    match range {
        DifferentialRange::L05D => 5.0,
        DifferentialRange::L10D => 10.0,
        DifferentialRange::L30D => 30.0,
        DifferentialRange::L60D => 60.0,
        DifferentialRange::L100D => 100.0,
    }
}

/// The differential pressure in pascals, in `f64`, from the transfer function of DS-0432 Rev E,
/// page 4, with the range of the data sheet in inches of water.
pub fn reference_differential_pa(range: DifferentialRange, pdig: f64) -> f64 {
    let cal_range = 2.0 * nominal_inches(range) * INCH_OF_WATER_F64;
    1.25 * (pdig - 8_388_608.0) / 16_777_216.0 * cal_range
}

/// The absolute pressure in pascals, in `f64`, from the transfer function of DS-0432 Rev E,
/// page 4.
pub fn reference_absolute_pa(pdig: f64) -> f64 {
    let mbar = 250.0 + 1.25 * (pdig - 0.1 * 16_777_216.0) / 16_777_216.0 * 1000.0;
    mbar * 100.0
}

/// The temperature in °C, in `f64`, from the transfer function of page 4.
pub fn reference_temperature_c(raw_temperature: u32) -> f64 {
    f64::from(raw_temperature) * 155.0 / 16_777_216.0 - 45.0
}
