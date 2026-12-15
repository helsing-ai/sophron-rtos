// @relation(SPH-LIB-DEV-028, SPH-LIB-DEV-014, SPH-LIB-DEV-031, SPH-LIB-DEV-032, SPH-LIB-DEV-033, SPH-LIB-DEV-034, SPH-LIB-DEV-035, SPH-LIB-DEV-036, SPH-LIB-DEV-037, SPH-LIB-DEV-040, SPH-LIB-DEV-055, SPH-LIB-DEV-058, SPH-LIB-DEV-059, SPH-LIB-DEV-062, SPH-LIB-DEV-063, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! INA226, INA228, INA237 and INA238 power monitor driver (I2C).
//!
//! The four parts share one protocol: a register address, then two or three data bytes with the
//! most significant byte first. They differ in the register map, the register widths, the LSB of
//! each result and the constant of the calibration. The caller names the [`Part`], and the
//! tables in this module hold each difference. No other code branches on the part.
//!
//! The driver measures with the shunt range of 163.84 mV (81.92 mV on the INA226), the range
//! that the parts have after a reset. It gives the current in amperes through a calibration
//! register that holds the shunt resistance and a round current LSB: [`Calibration::new`]
//! refuses an input for which no valid register value exists.
//!
//! # Sample and units
//!
//! [`Ina2xx::read`] gives a [`Power`]: the bus voltage in volts and the current in amperes. The
//! power, the shunt voltage and the die temperature are not in that type. [`Ina2xx::read_raw`]
//! gives the raw registers of the same conversion, and [`Calibration::power_watts`],
//! [`Calibration::shunt_voltage_volts`] and [`Calibration::die_temperature_celsius`] convert
//! them. These conversions are pure functions of the raw values, so the tests and the proofs run
//! them without a bus. The parts do not measure three axes, so the axis rule does not apply.
//!
//! # Identity
//!
//! `configure` calls `probe` first and refuses another part. The INA237 has no device ID
//! register, so `probe` checks the manufacturer ID only and cannot refuse an INA238 that the
//! caller names as an INA237.
//!
//! # Configuration check
//!
//! `configure` reads back each register that it wrote: the calibration register, CONFIG,
//! ADC_CONFIG (not on the INA226) and, on the INA228, INA237 and INA238, the ALATCH bit of
//! DIAG_ALRT. The compare leaves out bit 15 of CONFIG (the reset bit, which clears by itself) and
//! bit 15 of the calibration register (reserved). [`Health::health`] compares the calibration
//! register, CONFIG and ADC_CONFIG with the values that `configure` wrote. It reads no status
//! register, because a read of a status register clears the conversion-ready flag. A part that
//! resets loses its calibration, and its current then reads zero with no error; `health` finds
//! this.
//!
//! # New sample
//!
//! The driver sets ALATCH (bit 15 of DIAG_ALRT) on the INA228, INA237 and INA238, so that a read
//! of DIAG_ALRT clears the flag in each table of the data sheets. A read checks the
//! conversion-ready flag once and gives `Ok(None)` when it is not set. The flag of each part:
//!
//! | Part | Flag | A read of the register clears it | Data sheet |
//! | --- | --- | --- | --- |
//! | INA226 | CVRF, bit 3 of Mask/Enable (06h) | Yes, and a write of CONFIG | 6.3.1 p11; 7.1.7, Table 7-12 p26, CVRF text p27 |
//! | INA228 | CNVRF, bit 1 of DIAG_ALRT (0Bh) | Yes, and a write of ADC_CONFIG | 7.3.4 p14; 7.6.1.12, Table 7-16 p26 to p28 |
//! | INA237 | CNVRF, bit 1 of DIAG_ALRT (0Bh) | Yes, and a write of ADC_CONFIG | 7.3.4 p14; 7.6.1.9, Table 7-13 p25 |
//! | INA238 | CNVRF, bit 1 of DIAG_ALRT (0Bh) | Yes, and a write of ADC_CONFIG | 6.3.4 p14; 6.6.1.9, Table 6-13 p26 |
//!
//! The text of sections 7.3.4 and 6.3.4 says that a read of DIAG_ALRT clears CNVRF with no
//! condition. The register tables say it with ALATCH = 1. The driver sets ALATCH, so both agree.
//!
//! # One conversion
//!
//! The five result registers are five bus transfers. The data sheets say that the result
//! registers hold the values of the last completed conversion until the next completed
//! conversion replaces them, and that the flag is set when a conversion completes. A read goes
//! in this order: read the flag (which clears it), read the five registers, read the flag again.
//! A second flag that is clear shows that no conversion completed during the five transfers, so
//! all registers come from the conversion that set the first flag. A second flag that is set
//! shows that a conversion completed during the transfers, and the driver reads the registers
//! again. After three attempts it gives [`Error::UnstableRead`].
//!
//! # Range
//!
//! A read refuses a raw value outside the range of the configuration with
//! [`Error::OutOfRange`]. The ranges are:
//!
//! - bus voltage: 0 V to the input range of the part, 36 V (INA226) or 85 V (INA228, INA237,
//!   INA238), from the table of recommended operating conditions;
//! - current: plus and minus the maximum current that the caller gave to [`Calibration::new`];
//! - power: 0 W to the product of the bus voltage range and the maximum current;
//! - die temperature (not the INA226): -40 degrees Celsius to +125 degrees Celsius, the range
//!   that the package limits the sensor to.
//!
//! Each limit is a count of the register, so the check is an integer compare. A value that is
//! inside these limits converts to a finite number, so a decoded value is never not finite. The
//! shunt voltage register covers exactly the shunt range, so it needs no limit of its own.
//!
//! # Saturation (SPH-LIB-DEV-062)
//!
//! [`Ina2xx::read`] refuses a conversion with a count at a limit of its format at which the part
//! clips its input, with [`Error::Saturated`]. Bit 0 of `channels` is the voltage and bit 1 is the
//! current, in the order of [`Power`]:
//!
//! | Bit | Register | Limits refused as a saturation |
//! | --- | --- | --- |
//! | 0 | Bus voltage | The highest positive count: 0x7FFF (INA226, INA237, INA238) or 0x7FFFF (INA228) |
//! | 1 | Shunt voltage or current | The lowest and the highest count of the signed format: -32768 and 32767 (INA226, INA237, INA238) or -524288 and 524287 (INA228) |
//!
//! A bus voltage of zero is not a saturation: the VBUS pin measures only positive voltages, and
//! 0 V is the true reading of a rail that is off (INA226 data sheet, section 7.1.3; INA228, INA237
//! and INA238, the VBUS register). A quantity outside its range on a channel that is not saturated
//! wins, with [`Error::OutOfRange`]. The power check is left out when a channel is saturated,
//! because the power is the product of the two.
//!
//! # Writes (SPH-LIB-DEV-063)
//!
//! The driver writes these registers only, each R/W in the register map of each data sheet:
//!
//! | Register | INA226 | INA228, INA237, INA238 | Values |
//! | --- | --- | --- | --- |
//! | CONFIG | 0x00 | 0x00 | 0x8000, the reset; then 0x4527 (INA226) or 0x0000 |
//! | ADC_CONFIG | none | 0x01 | 0xFB6A |
//! | Calibration, SHUNT_CAL | 0x05 | 0x02 | The value of the [`Calibration`], 15 bits |
//! | DIAG_ALRT | none | 0x0B | 0x8001: ALATCH, and MEMSTAT at its reset value |
//!
//! Bit 15 of the calibration register is reserved, and the value has 15 bits. The reserved bits of
//! CONFIG (bits 3 to 0, and on the INA237 and INA238 bits 14 and 5) and of DIAG_ALRT (bits 11 to 8)
//! are written as 0. Bits 13 and 12 of the INA226 CONFIG have no name and are written as 0, as
//! their reset value is.
//!
//! # Correction (SPH-LIB-DEV-058)
//!
//! The calibration register holds the conversion from the shunt voltage to the current for the
//! nominal shunt resistance that the caller gives, as each data sheet defines it. It is not a
//! correction from samples. The driver does not apply the system calibration of the INA226 data
//! sheet from a measured current, and does not write SHUNT_TEMPCO of the INA228.
//!
//! # Self-test (SPH-LIB-DEV-059)
//!
//! The data sheets describe no self-test, so the driver gives none.
//!
//! # Data-ready (SPH-LIB-DEV-055)
//!
//! The ALERT pin of each part is an open-drain output (INA226 table 4-1; INA228, INA237 and INA238,
//! the pin table and APOL in DIAG_ALRT), so it cannot be push-pull. The driver does not configure
//! it, and reads the conversion-ready flag.
//!
//! # Blocking time
//!
//! The figures assume a bus clock of 400 kHz, the maximum of the INA237, and 0.15 ms for one
//! transfer of up to three data bytes.
//!
//! - `configure` blocks for at most 124 ms: 10 ms after the reset write, ten waits of 10 ms in
//!   11 polls of the reset bit, and 10 ms of settle, which is 120 ms of waits, plus 22 transfers
//!   (2 identity reads, the reset write, 11 polls, 4 writes and 4 read-backs) of 0.15 ms, which
//!   is 3.3 ms. A reset that ends at the first poll takes about 22 ms.
//! - `read` and `read_raw` never wait. They block for at most 3 ms: 19 transfers (one flag read,
//!   then three attempts of five registers and one flag read) of 0.15 ms.
//! - `health` never waits. It makes three transfers, which is 0.45 ms.
//!
//! The parts have no FIFO.

use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;

use crate::health::Health;
use crate::sensor::{saturated_channels, Power, Sensor};

/// The manufacturer ID of Texas Instruments (the ASCII characters "TI").
pub const MANUFACTURER_ID_VALUE: u16 = 0x5449;

/// The 7-bit address of a part with both address pins on GND.
pub const DEFAULT_ADDRESS: u8 = 0x40;

const CONFIG_RESET: u16 = 0x8000;
// The reset bit clears when the reset ends.
const CONFIG_RESET_MASK: u16 = 0x8000;
// The reserved bit 15 of the calibration register is not compared.
const CALIBRATION_MASK: u16 = 0x7FFF;
// ALATCH is bit 15 of DIAG_ALRT. With it set, a read of the register clears the conversion-ready
// flag. Bit 0 keeps its reset value, because it is the memory status bit.
const DIAG_ALRT_LATCHED: u16 = 0x8001;
const DIAG_ALRT_ALATCH_MASK: u16 = 0x8000;
// ADCRANGE = 0 (the wide range), no conversion delay.
const CONFIG_RANGE_WIDE: u16 = 0x0000;
// INA226: reset value of bit 14, 16 averages, 1.1 ms conversions, shunt and bus continuous.
const CONFIG_INA226_CONTINUOUS: u16 = 0x4527;
// INA228, INA237, INA238: continuous bus, shunt and temperature, 1.052 ms conversions, 16 averages.
const ADC_CONFIG_CONTINUOUS: u16 = 0xFB6A;

// The reset takes up to 10 ms, then the status is polled every 10 ms.
const RESET_WAIT_MS: u32 = 10;
const RESET_POLL_RETRIES: u32 = 10;
// The first conversion of the new configuration needs a settling wait.
const SETTLE_WAIT_MS: u32 = 10;

// A read that sees a new conversion complete during its transfers reads again this many times.
const READ_ATTEMPTS: u32 = 3;

// The bits of the mask of a saturated conversion, in the order of `Power`.
const SATURATED_VOLTAGE: u8 = 0x01;
const SATURATED_CURRENT: u8 = 0x02;

// A shunt calibration register holds 15 bits.
const SHUNT_CAL_MAX: f64 = 32767.0;

/// A part of the family. The caller gives it, and the identity check of [`Sensor::probe`] refuses
/// a device that is a different part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum Part {
    /// INA226: 16-bit registers, calibration at 0x05, no temperature.
    Ina226,
    /// INA228: 20-bit and 24-bit registers, a larger calibration constant.
    Ina228,
    /// INA237: 16-bit registers, no device ID register.
    Ina237,
    /// INA238: the register map of the INA237, with a device ID register.
    Ina238,
}

/// The format of a result register. It gives the width on the bus and the way to extract the
/// value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub enum Format {
    /// Signed 16 bit.
    I16,
    /// Unsigned 16 bit.
    U16,
    /// Unsigned 15 bit: bit 15 is not used.
    U15,
    /// Signed 12 bit in bits 15 to 4.
    I12Hi16,
    /// Signed 20 bit in bits 23 to 4 of a 24-bit register.
    I20Hi24,
    /// Unsigned 20 bit in bits 23 to 4 of a 24-bit register.
    U20Hi24,
    /// Unsigned 24 bit.
    U24,
}

/// The number of data bytes of a register.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Width {
    /// Two data bytes.
    Bytes2,
    /// Three data bytes.
    Bytes3,
}

impl Format {
    /// The width of the register on the bus.
    pub const fn width(self) -> Width {
        match self {
            Format::I16 | Format::U16 | Format::U15 | Format::I12Hi16 => Width::Bytes2,
            Format::I20Hi24 | Format::U20Hi24 | Format::U24 => Width::Bytes3,
        }
    }

    /// Extract the value from the bytes of the register, most significant byte first. The
    /// bytes are in the low bits of `raw`: 16 bits for a 2-byte register, 24 bits for a 3-byte
    /// register.
    pub const fn extract(self, raw: u32) -> i32 {
        let word = raw & 0xFFFF;
        let long = raw & 0x00FF_FFFF;
        match self {
            Format::I16 => (word as u16 as i16) as i32,
            Format::U16 => word as i32,
            Format::U15 => (word & 0x7FFF) as i32,
            Format::I12Hi16 => ((word as u16 as i16) >> 4) as i32,
            Format::I20Hi24 => ((long << 8) as i32) >> 12,
            Format::U20Hi24 => (long >> 4) as i32,
            Format::U24 => long as i32,
        }
    }
}

/// A result register: its address and its format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Field {
    /// The register address.
    pub reg: u8,
    /// The format of the register.
    pub format: Format,
}

/// Everything that differs between the parts.
#[derive(Clone, Copy, Debug)]
struct Spec {
    config: u8,
    adc_config: Option<u8>,
    calibration: u8,
    // The register with the conversion-ready flag and the math overflow flag.
    status: u8,
    ready_mask: u16,
    overflow_mask: u16,
    // The value that `configure` writes to the status register, where the part needs one.
    status_latch: Option<u16>,
    // The bits of CONFIG that the read-back compares.
    config_mask: u16,
    shunt: Field,
    bus: Field,
    current: Field,
    power: Field,
    temperature: Option<Field>,
    // The die temperature range of the package, in counts of the temperature register.
    temperature_counts: Option<(i32, i32)>,
    // The highest positive count of the bus voltage register, where the part clips.
    bus_saturation: i32,
    // The lowest and the highest count of the shunt voltage and current registers.
    signed_saturation: (i32, i32),
    // The input range of the bus voltage, in counts of the bus voltage register.
    bus_max_counts: u32,
    bus_max_v: f64,
    manufacturer_id: u8,
    device_id: Option<u8>,
    // The part number in bits 15 to 4 of the device ID register.
    die_id: u16,
    // The low byte of the part number, which `Sensor::probe` returns.
    model: u8,
    shunt_lsb_v: f64,
    bus_lsb_v: f64,
    temperature_lsb_c: f64,
    // The power LSB, in units of the current LSB.
    power_ratio: f64,
    // The minimum current LSB is the maximum current divided by this number.
    current_divisor: f64,
}

const fn field(reg: u8, format: Format) -> Field {
    Field { reg, format }
}

const INA226: Spec = Spec {
    config: 0x00,
    adc_config: None,
    calibration: 0x05,
    // Mask/Enable: CVRF is bit 3 and OVF is bit 2.
    status: 0x06,
    ready_mask: 0x0008,
    overflow_mask: 0x0004,
    status_latch: None,
    config_mask: 0x7FFF,
    shunt: field(0x01, Format::I16),
    bus: field(0x02, Format::U15),
    current: field(0x04, Format::I16),
    power: field(0x03, Format::U16),
    temperature: None,
    temperature_counts: None,
    bus_saturation: 0x7FFF,
    signed_saturation: (-32_768, 32_767),
    // 36 V at 1.25 mV per count.
    bus_max_counts: 28_800,
    bus_max_v: 36.0,
    manufacturer_id: 0xFE,
    device_id: Some(0xFF),
    die_id: 0x226,
    model: 0x26,
    shunt_lsb_v: 2.5e-6,
    bus_lsb_v: 1.25e-3,
    temperature_lsb_c: 0.0,
    power_ratio: 25.0,
    current_divisor: 32_768.0,
};

const INA228: Spec = Spec {
    config: 0x00,
    adc_config: Some(0x01),
    calibration: 0x02,
    // DIAG_ALRT: CNVRF is bit 1 and MATHOF is bit 9.
    status: 0x0B,
    ready_mask: 0x0002,
    overflow_mask: 0x0200,
    status_latch: Some(DIAG_ALRT_LATCHED),
    // Bit 14 (RSTACC) is not compared: the data sheet does not say that it clears by itself.
    config_mask: 0x3FFF,
    shunt: field(0x04, Format::I20Hi24),
    bus: field(0x05, Format::U20Hi24),
    current: field(0x07, Format::I20Hi24),
    power: field(0x08, Format::U24),
    temperature: Some(field(0x06, Format::I16)),
    // -40 and +125 degrees Celsius at 7.8125 mdegC per count.
    temperature_counts: Some((-5_120, 16_000)),
    bus_saturation: 0x7_FFFF,
    signed_saturation: (-524_288, 524_287),
    // 85 V at 195.3125 uV per count.
    bus_max_counts: 435_200,
    bus_max_v: 85.0,
    manufacturer_id: 0x3E,
    device_id: Some(0x3F),
    die_id: 0x228,
    model: 0x28,
    shunt_lsb_v: 312.5e-9,
    bus_lsb_v: 195.3125e-6,
    temperature_lsb_c: 7.8125e-3,
    power_ratio: 3.2,
    current_divisor: 524_288.0,
};

const INA237: Spec = Spec {
    config: 0x00,
    adc_config: Some(0x01),
    calibration: 0x02,
    status: 0x0B,
    ready_mask: 0x0002,
    overflow_mask: 0x0200,
    status_latch: Some(DIAG_ALRT_LATCHED),
    config_mask: 0x7FFF,
    shunt: field(0x04, Format::I16),
    bus: field(0x05, Format::U16),
    current: field(0x07, Format::I16),
    power: field(0x08, Format::U24),
    temperature: Some(field(0x06, Format::I12Hi16)),
    // -40 and +125 degrees Celsius at 125 mdegC per count.
    temperature_counts: Some((-320, 1_000)),
    bus_saturation: 0x7FFF,
    signed_saturation: (-32_768, 32_767),
    // 85 V at 3.125 mV per count.
    bus_max_counts: 27_200,
    bus_max_v: 85.0,
    manufacturer_id: 0x3E,
    device_id: None,
    die_id: 0x237,
    model: 0x37,
    shunt_lsb_v: 5e-6,
    bus_lsb_v: 3.125e-3,
    temperature_lsb_c: 0.125,
    power_ratio: 0.2,
    current_divisor: 32_768.0,
};

const INA238: Spec = Spec {
    device_id: Some(0x3F),
    die_id: 0x238,
    model: 0x38,
    ..INA237
};

impl Part {
    const fn spec(self) -> &'static Spec {
        match self {
            Part::Ina226 => &INA226,
            Part::Ina228 => &INA228,
            Part::Ina237 => &INA237,
            Part::Ina238 => &INA238,
        }
    }

    /// The result register of the shunt voltage.
    pub const fn shunt_field(self) -> Field {
        self.spec().shunt
    }

    /// The result register of the bus voltage.
    pub const fn bus_field(self) -> Field {
        self.spec().bus
    }

    /// The result register of the current.
    pub const fn current_field(self) -> Field {
        self.spec().current
    }

    /// The result register of the power.
    pub const fn power_field(self) -> Field {
        self.spec().power
    }

    /// The result register of the die temperature. The INA226 has none.
    pub const fn temperature_field(self) -> Option<Field> {
        self.spec().temperature
    }

    /// The address of the calibration register.
    pub const fn calibration_register(self) -> u8 {
        self.spec().calibration
    }

    /// The address of the device ID register. The INA237 has none.
    pub const fn device_id_register(self) -> Option<u8> {
        self.spec().device_id
    }

    /// Whether a device ID register value is the identity of this part. The low 4 bits hold the
    /// die revision, so they are not compared. A part without a device ID register accepts no
    /// value.
    pub const fn matches_device_id(self, id: u16) -> bool {
        let spec = self.spec();
        spec.device_id.is_some() && (id >> 4) == spec.die_id
    }

    /// The least significant byte of the part number: 0x26, 0x28, 0x37 or 0x38.
    pub const fn model(self) -> u8 {
        self.spec().model
    }

    /// The smallest current LSB, in amperes, that covers `max_current_a` with the full range of
    /// the current register.
    pub fn min_current_lsb(self, max_current_a: f64) -> f64 {
        max_current_a / self.spec().current_divisor
    }

    /// The value of the calibration register for a current LSB and a shunt resistance, rounded
    /// to the nearest integer. The result is `None` when no valid register value exists: the
    /// input is not finite, the value is less than 1, or it does not fit 15 bits.
    pub fn shunt_cal(self, current_lsb_a: f64, shunt_ohm: f64) -> Option<u16> {
        let product = current_lsb_a * shunt_ohm;
        // The INA226 divides by the product, and the other parts multiply by it.
        let scaled = match self {
            Part::Ina226 => 0.00512 / product,
            Part::Ina228 => 13_107.2e6 * product,
            Part::Ina237 | Part::Ina238 => 819.2e6 * product,
        };
        let rounded = scaled + 0.5;
        // NaN fails both comparisons.
        if (1.0..=SHUNT_CAL_MAX + 0.5).contains(&rounded) {
            Some(rounded as u16)
        } else {
            None
        }
    }
}

/// The reason that no valid calibration exists for an input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalibrationError {
    /// The shunt resistance is zero, negative or not finite.
    ShuntResistance,
    /// The maximum current is zero, negative or not finite.
    MaximumCurrent,
    /// The calibration register value is less than 1 or does not fit 15 bits.
    ShuntCalOutOfRange,
}

// Candidate mantissas of the round current LSB: 1, 2 and 5 times a power of ten.
const MANTISSAS: [f64; 3] = [1.0, 2.0, 5.0];

// 10 to the power `n`. The product of exact powers of ten is exact up to 10^22.
fn pow10(n: u32) -> f64 {
    let mut value = 1.0;
    for _ in 0..n {
        value *= 10.0;
    }
    value
}

// `mantissa` times 10 to the power `exp`, with one rounding only: a division gives the nearest
// value to a negative power of ten, where a repeated multiplication by 0.1 would drift.
fn scale_decimal(mantissa: f64, exp: i32) -> f64 {
    if exp >= 0 {
        mantissa * pow10(exp.unsigned_abs())
    } else {
        mantissa / pow10(exp.unsigned_abs())
    }
}

// The decimal exponent of `x`, to within one: 10^e <= x < 10^(e+1) for exact arithmetic.
fn estimate_exponent(x: f64) -> i32 {
    let mut value = x;
    let mut exp = 0i32;
    while value >= 10.0 {
        value /= 10.0;
        exp = exp.saturating_add(1);
    }
    while value < 1.0 {
        value *= 10.0;
        exp = exp.saturating_sub(1);
    }
    exp
}

/// The smallest of 1, 2 and 5 times a power of ten that is not less than `min_lsb`. The
/// result is `None` when `min_lsb` is not finite or not positive.
pub fn round_current_lsb(min_lsb: f64) -> Option<f64> {
    if !(min_lsb.is_finite() && min_lsb > 0.0) {
        return None;
    }
    let exp = estimate_exponent(min_lsb);
    // The estimate is within one, so three decades hold the answer.
    for decade in exp.saturating_sub(1)..=exp.saturating_add(1) {
        for mantissa in MANTISSAS {
            let candidate = scale_decimal(mantissa, decade);
            if candidate >= min_lsb {
                return Some(candidate);
            }
        }
    }
    None
}

// One count above the truncated value. The core library has no `ceil`, and one spare count keeps
// a value at the limit inside the range.
fn round_up_counts(x: f64) -> i32 {
    (x as i32).saturating_add(1)
}

/// The calibration of a part: the current LSB, the value of the calibration register and the
/// range of the current and the power that follow from the maximum current.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub struct Calibration {
    part: Part,
    current_lsb_a: f64,
    shunt_cal: u16,
    // The largest magnitude of the current register that the maximum current allows.
    current_max_counts: i32,
    // The largest value of the power register: the bus voltage range at the maximum current.
    power_max_counts: i32,
}

impl Calibration {
    /// Calculate the calibration for a shunt resistance and a maximum current. The current LSB
    /// is the smallest 1, 2 or 5 times a power of ten that covers the maximum current.
    ///
    /// Returns an error when the shunt resistance or the maximum current is not a positive
    /// finite number, and when the calibration register value does not fit the register.
    pub fn new(part: Part, shunt_ohm: f32, max_current_a: f32) -> Result<Self, CalibrationError> {
        let shunt = f64::from(shunt_ohm);
        let max_current = f64::from(max_current_a);
        if !(shunt.is_finite() && shunt > 0.0) {
            return Err(CalibrationError::ShuntResistance);
        }
        if !(max_current.is_finite() && max_current > 0.0) {
            return Err(CalibrationError::MaximumCurrent);
        }
        // The calibration and the decode use the LSB at single precision, which is the precision
        // of the value that the caller reads back from the driver.
        let current_lsb_a = round_current_lsb(part.min_current_lsb(max_current))
            .map(|lsb| f64::from(lsb as f32))
            .ok_or(CalibrationError::ShuntCalOutOfRange)?;
        let shunt_cal = part
            .shunt_cal(current_lsb_a, shunt)
            .ok_or(CalibrationError::ShuntCalOutOfRange)?;
        let spec = part.spec();
        // The limits round up, so that a value at the maximum current is not refused.
        let current_max_counts = round_up_counts(max_current / current_lsb_a);
        let power_max_counts =
            round_up_counts(spec.bus_max_v * max_current / (spec.power_ratio * current_lsb_a));
        Ok(Self {
            part,
            current_lsb_a,
            shunt_cal,
            current_max_counts,
            power_max_counts,
        })
    }

    /// The part that the calibration is for.
    pub const fn part(&self) -> Part {
        self.part
    }

    /// The current LSB in amperes.
    pub const fn current_lsb_a(&self) -> f64 {
        self.current_lsb_a
    }

    /// The value for the calibration register.
    pub const fn shunt_cal(&self) -> u16 {
        self.shunt_cal
    }

    /// The mask of the channels of a raw sample at a limit at which the part clips: bit 0 is the
    /// bus voltage at its highest count, bit 1 is the shunt voltage or the current at a limit of
    /// its signed format.
    pub fn saturated_channels(&self, raw: &RawSample) -> u8 {
        let spec = self.part.spec();
        let (low, high) = spec.signed_saturation;
        let voltage = saturated_channels(&[raw.bus], spec.bus_saturation, spec.bus_saturation);
        let current = saturated_channels(&[raw.shunt, raw.current], low, high);
        let current_bit = u8::from(current != 0).wrapping_shl(1);
        voltage | current_bit
    }

    /// Check that each raw value is inside the range of the configuration. The bus voltage and
    /// the power are not negative and not above their limits. The current is within plus and
    /// minus the maximum current. The die temperature is within the range of the package. The
    /// result names the first quantity that is outside its range.
    pub fn check_range(&self, raw: &RawSample) -> Result<(), Quantity> {
        self.check_range_except(raw, 0)
    }

    /// [`Calibration::check_range`], with the checks of the channels of `saturated` left out:
    /// bit 0 leaves out the bus voltage, bit 1 the current, and either leaves out the power.
    fn check_range_except(&self, raw: &RawSample, saturated: u8) -> Result<(), Quantity> {
        let spec = self.part.spec();
        let bus_checked = saturated & SATURATED_VOLTAGE == 0;
        let current_checked = saturated & SATURATED_CURRENT == 0;
        let bus_fault = raw.bus < 0 || i64::from(raw.bus) > i64::from(spec.bus_max_counts);
        if bus_checked && bus_fault {
            return Err(Quantity::BusVoltage);
        }
        let current_fault = i64::from(raw.current).abs() > i64::from(self.current_max_counts);
        if current_checked && current_fault {
            return Err(Quantity::Current);
        }
        let power_fault = raw.power < 0 || raw.power > self.power_max_counts;
        if saturated == 0 && power_fault {
            return Err(Quantity::Power);
        }
        if let Some((low, high)) = spec.temperature_counts {
            if raw.temperature < low || raw.temperature > high {
                return Err(Quantity::DieTemperature);
            }
        }
        Ok(())
    }

    /// The bus voltage and the current of a raw sample, in the shared sample type.
    pub fn power_sample(&self, raw: &RawSample) -> Power {
        Power {
            voltage_volts: self.bus_voltage_volts(raw),
            current_amps: self.current_amps(raw),
        }
    }

    /// The bus voltage in volts.
    pub fn bus_voltage_volts(&self, raw: &RawSample) -> f32 {
        (f64::from(raw.bus) * self.part.spec().bus_lsb_v) as f32
    }

    /// The current in amperes. It is negative for a reverse current.
    pub fn current_amps(&self, raw: &RawSample) -> f32 {
        (f64::from(raw.current) * self.current_lsb_a) as f32
    }

    /// The power in watts.
    pub fn power_watts(&self, raw: &RawSample) -> f32 {
        (f64::from(raw.power) * (self.part.spec().power_ratio * self.current_lsb_a)) as f32
    }

    /// The voltage across the shunt in volts. It is negative for a reverse current.
    pub fn shunt_voltage_volts(&self, raw: &RawSample) -> f32 {
        (f64::from(raw.shunt) * self.part.spec().shunt_lsb_v) as f32
    }

    /// The die temperature in degrees Celsius. The INA226 has no temperature sensor, so its
    /// result is `None`.
    pub fn die_temperature_celsius(&self, raw: &RawSample) -> Option<f32> {
        let spec = self.part.spec();
        spec.temperature
            .map(|_| (f64::from(raw.temperature) * spec.temperature_lsb_c) as f32)
    }
}

/// The quantity of a raw sample that is outside its range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quantity {
    /// The bus voltage.
    BusVoltage,
    /// The current.
    Current,
    /// The power.
    Power,
    /// The die temperature.
    DieTemperature,
}

/// The raw result registers of one conversion, after the extraction of each value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub struct RawSample {
    /// The shunt voltage register.
    pub shunt: i32,
    /// The bus voltage register.
    pub bus: i32,
    /// The current register.
    pub current: i32,
    /// The power register.
    pub power: i32,
    /// The die temperature register. It is zero for a part without one.
    pub temperature: i32,
}

/// The identity words that a device returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identity {
    /// The manufacturer ID register.
    pub manufacturer: u16,
    /// The device ID register. The INA237 has none.
    pub device: Option<u16>,
}

/// An error of the driver. `E` is the error of the bus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// The bus failed.
    Bus(E),
    /// The manufacturer ID is not that of Texas Instruments.
    WrongManufacturer {
        /// The value that the device returned.
        found: u16,
    },
    /// The device ID is not that of the part that the caller gave.
    WrongDevice {
        /// The value that the device returned.
        found: u16,
    },
    /// The reset bit did not clear in the time that the data sheet allows.
    ResetTimeout,
    /// A register does not hold the value that `configure` wrote.
    ReadBack {
        /// The register address.
        register: u8,
        /// The value that `configure` wrote, with the bits that are not compared set to zero.
        wrote: u16,
        /// The value that the part returned, with the bits that are not compared set to zero.
        read: u16,
    },
    /// The part does not hold the configuration that `configure` wrote. A part that reset gives
    /// this error.
    ConfigurationLost {
        /// The register address.
        register: u8,
        /// The value that `configure` wrote, with the bits that are not compared set to zero.
        expected: u16,
        /// The value that the part returned, with the bits that are not compared set to zero.
        found: u16,
    },
    /// `configure` has not completed, so the part has no known calibration.
    NotConfigured,
    /// A raw value is outside the range of the configuration.
    OutOfRange(Quantity),
    /// The part set its math overflow flag, so the current and the power can be wrong.
    MathOverflow,
    /// A new conversion completed during each attempt to read the registers.
    UnstableRead,
    /// A count is at a limit at which the part clips its input.
    Saturated {
        /// One bit for each saturated channel: bit 0 is the voltage, bit 1 is the current.
        channels: u8,
    },
}

// The registers that `configure` wrote, masked to the bits that are compared.
#[derive(Clone, Copy, Debug)]
struct Written {
    calibration: u16,
    config: u16,
    adc_config: Option<u16>,
}

/// An INA226, INA228, INA237 or INA238 over a blocking `I2c` bus.
pub struct Ina2xx<I2C> {
    i2c: I2C,
    addr: u8,
    calibration: Calibration,
    written: Option<Written>,
}

impl<I2C: I2c> Ina2xx<I2C> {
    /// Wrap an owned I2C bus. `addr` is the 7-bit address that the pins A0 and A1 select, for
    /// example [`DEFAULT_ADDRESS`]. The calibration gives the part.
    pub fn new(i2c: I2C, addr: u8, calibration: Calibration) -> Self {
        Self {
            i2c,
            addr,
            calibration,
            written: None,
        }
    }

    /// Recover the underlying I2C bus.
    pub fn release(self) -> I2C {
        self.i2c
    }

    /// The 7-bit bus address.
    pub fn address(&self) -> u8 {
        self.addr
    }

    /// The part that the driver expects.
    pub fn part(&self) -> Part {
        self.calibration.part
    }

    /// The calibration that [`Sensor::configure`] writes.
    pub fn calibration(&self) -> &Calibration {
        &self.calibration
    }

    fn read_u16(&mut self, reg: u8) -> Result<u16, Error<I2C::Error>> {
        let mut bytes = [0u8; 2];
        self.i2c
            .write_read(self.addr, &[reg], &mut bytes)
            .map_err(Error::Bus)?;
        Ok(u16::from_be_bytes(bytes))
    }

    fn read_u24(&mut self, reg: u8) -> Result<u32, Error<I2C::Error>> {
        let mut bytes = [0u8; 3];
        self.i2c
            .write_read(self.addr, &[reg], &mut bytes)
            .map_err(Error::Bus)?;
        Ok(u32::from_be_bytes([0, bytes[0], bytes[1], bytes[2]]))
    }

    fn read_field(&mut self, field: Field) -> Result<i32, Error<I2C::Error>> {
        let raw = match field.format.width() {
            Width::Bytes2 => u32::from(self.read_u16(field.reg)?),
            Width::Bytes3 => self.read_u24(field.reg)?,
        };
        Ok(field.format.extract(raw))
    }

    fn write_u16(&mut self, reg: u8, value: u16) -> Result<(), Error<I2C::Error>> {
        let [hi, lo] = value.to_be_bytes();
        self.i2c
            .write(self.addr, &[reg, hi, lo])
            .map_err(Error::Bus)
    }

    /// Read the manufacturer ID and, where the part has the register, the device ID.
    pub fn read_identity(&mut self) -> Result<Identity, Error<I2C::Error>> {
        let part = self.calibration.part;
        let manufacturer = self.read_u16(part.spec().manufacturer_id)?;
        let device = match part.device_id_register() {
            Some(reg) => Some(self.read_u16(reg)?),
            None => None,
        };
        Ok(Identity {
            manufacturer,
            device,
        })
    }

    // Read the five result registers in one pass.
    fn read_registers(&mut self) -> Result<RawSample, Error<I2C::Error>> {
        let part = self.calibration.part;
        let shunt = self.read_field(part.shunt_field())?;
        let bus = self.read_field(part.bus_field())?;
        let current = self.read_field(part.current_field())?;
        let power = self.read_field(part.power_field())?;
        let temperature = match part.temperature_field() {
            Some(field) => self.read_field(field)?,
            None => 0,
        };
        Ok(RawSample {
            shunt,
            bus,
            current,
            power,
            temperature,
        })
    }

    /// Read the raw result registers of one conversion: the shunt voltage, the bus voltage, the
    /// current, the power and the die temperature.
    ///
    /// The result is `Ok(None)` when the part reports no new conversion since the last read. The
    /// call never waits. It gives [`Error::NotConfigured`] before `configure` has completed, and
    /// [`Error::MathOverflow`] when the part flags an overflow. The module documentation states
    /// how the read keeps the registers of one conversion together.
    pub fn read_raw(&mut self) -> Result<Option<RawSample>, Error<I2C::Error>> {
        if self.written.is_none() {
            return Err(Error::NotConfigured);
        }
        let spec = self.calibration.part.spec();
        let status = self.read_u16(spec.status)?;
        if status & spec.ready_mask == 0 {
            return Ok(None);
        }
        let mut overflow = status & spec.overflow_mask != 0;
        for _ in 0..READ_ATTEMPTS {
            let raw = self.read_registers()?;
            let after = self.read_u16(spec.status)?;
            overflow |= after & spec.overflow_mask != 0;
            if after & spec.ready_mask != 0 {
                continue;
            }
            if overflow {
                return Err(Error::MathOverflow);
            }
            return Ok(Some(raw));
        }
        Err(Error::UnstableRead)
    }

    /// Read the bus voltage and the current of one new conversion. The result is `Ok(None)` when
    /// the part reports no new conversion. A value outside the range of the configuration gives
    /// [`Error::OutOfRange`], and a count at a limit at which the part clips gives
    /// [`Error::Saturated`]. The power, the shunt voltage and the die temperature come from
    /// [`Ina2xx::read_raw`] and the functions of [`Calibration`].
    pub fn read(&mut self) -> Result<Option<Power>, Error<I2C::Error>> {
        let Some(raw) = self.read_raw()? else {
            return Ok(None);
        };
        let channels = self.calibration.saturated_channels(&raw);
        self.calibration
            .check_range_except(&raw, channels)
            .map_err(Error::OutOfRange)?;
        if channels != 0 {
            return Err(Error::Saturated { channels });
        }
        Ok(Some(self.calibration.power_sample(&raw)))
    }

    // Reset the device and wait until the reset bit clears.
    fn reset<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Error<I2C::Error>> {
        let config = self.calibration.part.spec().config;
        self.write_u16(config, CONFIG_RESET)?;
        delay.delay_ms(RESET_WAIT_MS);
        for attempt in 0..=RESET_POLL_RETRIES {
            if self.read_u16(config)? & CONFIG_RESET_MASK == 0 {
                return Ok(());
            }
            // The last read has no wait after it: the timeout follows at once.
            if attempt < RESET_POLL_RETRIES {
                delay.delay_ms(RESET_WAIT_MS);
            }
        }
        Err(Error::ResetTimeout)
    }

    // Read a register and compare the compared bits with a value. The result is the masked
    // value that the part returned, and the masked expected value.
    fn read_masked(
        &mut self,
        reg: u8,
        mask: u16,
        value: u16,
    ) -> Result<(u16, u16), Error<I2C::Error>> {
        let found = self.read_u16(reg)? & mask;
        Ok((value & mask, found))
    }
}

impl<I2C: I2c> Sensor for Ina2xx<I2C> {
    type Error = Error<I2C::Error>;

    /// Check the manufacturer ID, and the device ID where the part has one. A device of another
    /// part gives an error. The result is the least significant byte of the part number.
    fn probe(&mut self) -> Result<u8, Self::Error> {
        let part = self.calibration.part;
        let manufacturer = self.read_u16(part.spec().manufacturer_id)?;
        if manufacturer != MANUFACTURER_ID_VALUE {
            return Err(Error::WrongManufacturer {
                found: manufacturer,
            });
        }
        match part.device_id_register() {
            Some(reg) => {
                let found = self.read_u16(reg)?;
                if part.matches_device_id(found) {
                    Ok(part.model())
                } else {
                    Err(Error::WrongDevice { found })
                }
            }
            None => Ok(part.model()),
        }
    }

    /// Check the identity, reset the device, write the calibration, start the continuous
    /// conversion, then read back each register that it wrote. A part of another type, or a
    /// register that does not hold its value, gives an error.
    fn configure<D: DelayNs>(&mut self, delay: &mut D) -> Result<(), Self::Error> {
        self.written = None;
        self.probe()?;
        let spec = self.calibration.part.spec();
        self.reset(delay)?;
        let written = self.write_configuration(spec)?;
        delay.delay_ms(SETTLE_WAIT_MS);
        self.verify_written(spec, &written)?;
        self.written = Some(written);
        Ok(())
    }
}

impl<I2C: I2c> Ina2xx<I2C> {
    // Write the calibration, the continuous conversion and the alert latch of the part. The
    // result holds the compared bits of each value that it wrote.
    fn write_configuration(&mut self, spec: &Spec) -> Result<Written, Error<I2C::Error>> {
        let shunt_cal = self.calibration.shunt_cal;
        self.write_u16(spec.calibration, shunt_cal)?;
        let (config, adc_config) = match spec.adc_config {
            Some(adc_register) => {
                self.write_u16(spec.config, CONFIG_RANGE_WIDE)?;
                self.write_u16(adc_register, ADC_CONFIG_CONTINUOUS)?;
                (CONFIG_RANGE_WIDE, Some(ADC_CONFIG_CONTINUOUS))
            }
            None => {
                self.write_u16(spec.config, CONFIG_INA226_CONTINUOUS)?;
                (CONFIG_INA226_CONTINUOUS, None)
            }
        };
        if let Some(latch) = spec.status_latch {
            self.write_u16(spec.status, latch)?;
        }
        Ok(Written {
            calibration: shunt_cal & CALIBRATION_MASK,
            config: config & spec.config_mask,
            adc_config,
        })
    }

    // Read back each register that `write_configuration` wrote, in the order that it wrote
    // them. The first register that does not hold its value gives an error.
    fn verify_written(&mut self, spec: &Spec, written: &Written) -> Result<(), Error<I2C::Error>> {
        self.verify_register(spec.calibration, CALIBRATION_MASK, written.calibration)?;
        self.verify_register(spec.config, spec.config_mask, written.config)?;
        if let (Some(reg), Some(value)) = (spec.adc_config, written.adc_config) {
            self.verify_register(reg, 0xFFFF, value)?;
        }
        if let Some(latch) = spec.status_latch {
            self.verify_register(spec.status, DIAG_ALRT_ALATCH_MASK, latch)?;
        }
        Ok(())
    }

    // Compare the masked bits of a register with the value that the driver wrote.
    fn verify_register(&mut self, reg: u8, mask: u16, value: u16) -> Result<(), Error<I2C::Error>> {
        let (wrote, read) = self.read_masked(reg, mask, value)?;
        if wrote != read {
            return Err(Error::ReadBack {
                register: reg,
                wrote,
                read,
            });
        }
        Ok(())
    }
}

impl<I2C: I2c> Health for Ina2xx<I2C> {
    type Error = Error<I2C::Error>;

    /// Read the calibration register, CONFIG and ADC_CONFIG, and compare them with the values
    /// that `configure` wrote. It writes nothing, waits for nothing and reads no status register.
    /// A part that reset gives [`Error::ConfigurationLost`], and a driver that is not configured
    /// gives [`Error::NotConfigured`].
    fn health(&mut self) -> Result<(), Self::Error> {
        let written = self.written.ok_or(Error::NotConfigured)?;
        let spec = self.calibration.part.spec();
        let mut checks = [
            Some((spec.calibration, CALIBRATION_MASK, written.calibration)),
            Some((spec.config, spec.config_mask, written.config)),
            None,
        ];
        if let (Some(reg), Some(value)) = (spec.adc_config, written.adc_config) {
            checks[2] = Some((reg, 0xFFFF, value));
        }
        for (reg, mask, value) in checks.into_iter().flatten() {
            let (expected, found) = self.read_masked(reg, mask, value)?;
            if expected != found {
                return Err(Error::ConfigurationLost {
                    register: reg,
                    expected,
                    found,
                });
            }
        }
        Ok(())
    }
}

#[cfg(kani)]
mod proofs;

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests;
