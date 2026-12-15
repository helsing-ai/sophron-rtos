// @relation(SPH-LIB-DEV-086, SPH-LIB-DEV-006, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The encoders of the sensor broadcasts that a DroneCAN node sends: raw air data, the magnetic
//! field strength and a range measurement.
//!
//! A node sends them ([`super::node`]) and the bench synthesises them ([`super::synth`]) with the
//! same code, so the bench injects the bytes that a node sends. Each encoder is the inverse of its
//! decoder in [`super::messages`] and takes the struct that the decoder gives.

use super::messages::{f32_to_f16, MagneticField, RangeMeasurement, RawAirData};

/// The length of a `uavcan.equipment.air_data.RawAirData` with an empty covariance.
pub const RAW_AIR_DATA_LEN: usize = 17;
/// The length of a `uavcan.equipment.ahrs.MagneticFieldStrength` with an empty covariance.
pub const MAGNETIC_FIELD_LEN: usize = 6;
/// The length of a `uavcan.equipment.range_sensor.Measurement`.
pub const RANGE_LEN: usize = 15;

/// The NaN that a node sends in a float16 field that it does not measure.
const F16_NAN: f32 = f32::NAN;

fn put_f16(out: &mut [u8], at: usize, v: f32) -> Option<()> {
    out.get_mut(at..at + 2)?
        .copy_from_slice(&f32_to_f16(v).to_le_bytes());
    Some(())
}

fn put_f32(out: &mut [u8], at: usize, v: f32) -> Option<()> {
    out.get_mut(at..at + 4)?.copy_from_slice(&v.to_le_bytes());
    Some(())
}

/// Encode raw air data, and give its length. The heater flags are zero, the covariance is empty,
/// and each float field that the node does not measure is NaN, as the DSDL assigns: the static
/// pressure, the two sensor temperatures and the pitot temperature.
///
/// @relation(SPH-LIB-DEV-086, SPH-LIB-DEV-006, scope=function)
pub fn encode_raw_air_data(air: &RawAirData, out: &mut [u8]) -> Option<usize> {
    out.get_mut(..RAW_AIR_DATA_LEN)?.fill(0);
    put_f32(out, 1, f32::NAN)?;
    put_f32(out, 5, air.differential_pressure_pa)?;
    put_f16(out, 9, F16_NAN)?;
    put_f16(out, 11, F16_NAN)?;
    put_f16(out, 13, air.static_air_temp_c + 273.15)?;
    put_f16(out, 15, F16_NAN)?;
    Some(RAW_AIR_DATA_LEN)
}

/// Encode a magnetic field with an empty covariance, and give its length. The wire unit is gauss.
///
/// @relation(SPH-LIB-DEV-086, SPH-LIB-DEV-006, scope=function)
pub fn encode_magnetic_field(field: &MagneticField, out: &mut [u8]) -> Option<usize> {
    out.get_mut(..MAGNETIC_FIELD_LEN)?.fill(0);
    for (i, axis) in field.field_ut.iter().enumerate() {
        put_f16(out, 2 * i, axis / 100.0)?;
    }
    Some(MAGNETIC_FIELD_LEN)
}

/// Encode a range measurement from `sensor_id`, and give its length. Bit 7 of the sensor ID
/// carries the trigger flag of the measurement. The timestamp, the beam orientation and the field
/// of view are zero.
///
/// @relation(SPH-LIB-DEV-086, SPH-LIB-DEV-006, scope=function)
pub fn encode_range(m: &RangeMeasurement, sensor_id: u8, out: &mut [u8]) -> Option<usize> {
    out.get_mut(..RANGE_LEN)?.fill(0);
    out[7] = (sensor_id & 0x7F) | if m.trigger_fired { 0x80 } else { 0 };
    // Two fields inside one byte: the one encoded first takes the high bits.
    out[12] = ((m.sensor_type.code() & 0x1F) << 3) | (m.reading_type.code() & 0x07);
    put_f16(out, 13, m.range_m)?;
    Some(RANGE_LEN)
}
