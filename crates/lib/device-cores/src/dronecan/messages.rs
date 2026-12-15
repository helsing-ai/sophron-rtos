// @relation(SPH-LIB-DEV-005, SPH-LIB-DEV-001, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! DroneCAN (UAVCAN v0) DSDL message decoders for the sensor-node broadcasts.
//!
//! Decode the messages a DroneCAN sensor node publishes: a rangefinder/LIDAR
//! measurement, raw air data, the magnetic field, and the GNSS fix. In the first
//! three, every field the host node needs is byte-aligned (a range float16 at byte 13,
//! sensor/reading type in byte 12, air-data float32/float16 on byte boundaries,
//! three field float16s), so they index the payload directly. `gnss.Fix2` is not
//! byte-aligned — it packs `int37`/`int27` coordinates and a 4/6/6-bit tail — so it
//! goes through `scalar_at`. Decoders are pure and take the reassembled transfer
//! payload.

/// range_sensor.Measurement data-type id.
pub const RANGE_MEASUREMENT_ID: u16 = 1050;
/// range_sensor.Measurement signature; it seeds the transfer CRC.
pub const RANGE_MEASUREMENT_SIGNATURE: u64 = 0x68FF_FE70_FC77_1952;
/// air_data.RawAirData data-type id.
pub const RAW_AIR_DATA_ID: u16 = 1027;
/// air_data.RawAirData signature; it seeds the transfer CRC.
pub const RAW_AIR_DATA_SIGNATURE: u64 = 0xC77D_F38B_A122_F5DA;
/// ahrs.MagneticFieldStrength data-type id.
pub const MAGNETIC_FIELD_ID: u16 = 1001;
/// ahrs.MagneticFieldStrength signature; it seeds the transfer CRC.
pub const MAGNETIC_FIELD_SIGNATURE: u64 = 0xE2A7_D4A9_460B_C2F2;
/// gnss.Fix2 data-type id.
pub const GNSS_FIX2_ID: u16 = 1063;
/// gnss.Fix2 signature; it seeds the transfer CRC.
pub const GNSS_FIX2_SIGNATURE: u64 = 0xCA41_E700_0F37_435F;

/// 1 gauss = 100 microtesla.
const GAUSS_TO_UT: f32 = 100.0;
const KELVIN_TO_CELSIUS: f32 = 273.15;

/// Convert an IEEE 754 half-precision value to f32 (no_std, no libm — assembles
/// the f32 bit pattern directly).
pub fn f16_to_f32(h: u16) -> f32 {
    let sign = ((h & 0x8000) as u32) << 16;
    let exp = (h >> 10) & 0x1F;
    let mant = (h & 0x03FF) as u32;
    let bits = if exp == 0 {
        if mant == 0 {
            sign // signed zero
        } else {
            // Subnormal: normalise into an f32 normal.
            let mut m = mant;
            let mut e: i32 = -14;
            while m & 0x0400 == 0 {
                m <<= 1;
                e -= 1;
            }
            let m = m & 0x03FF;
            sign | (((e + 127) as u32) << 23) | (m << 13)
        }
    } else if exp == 0x1F {
        sign | 0x7F80_0000 | (mant << 13) // inf / NaN
    } else {
        sign | (((exp as i32 - 15 + 127) as u32) << 23) | (mant << 13)
    };
    f32::from_bits(bits)
}

fn f16_at(p: &[u8], i: usize) -> f32 {
    f16_to_f32(u16::from_le_bytes([p[i], p[i + 1]]))
}

/// Convert an f32 to IEEE 754 half-precision (round to nearest, ties to even),
/// the inverse of [`f16_to_f32`]. Values above the half-precision range saturate
/// to +/-inf and values below the smallest subnormal flush to signed zero; NaN maps
/// to `0x7FFF`, the pattern libcanard produces, so a payload built here is byte-wise
/// what the sensor node would have sent — the node fills every field it does not
/// measure with NaN, and those bytes are most of several messages. Used to pack the
/// actuator ArrayCommand command_value (no_std, no libm — works on the f32 bit
/// pattern directly).
pub fn f32_to_f16(value: f32) -> u16 {
    let bits = value.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xFF) as i32;
    let mant = (bits & 0x007F_FFFF) as i32;

    if exp == 0xFF {
        if mant != 0 {
            return 0x7FFF; // NaN, as libcanard encodes it (sign discarded)
        }
        return sign | 0x7C00; // +/- inf
    }

    // Rebias the exponent: f32 bias 127, f16 bias 15.
    let e = exp - 127 + 15;

    if e >= 0x1F {
        return sign | 0x7C00; // overflow -> inf
    }
    if e <= 0 {
        if e < -10 {
            return sign; // underflow -> signed zero
        }
        // Subnormal f16: restore the implicit leading 1, shift into place, and
        // round to nearest even.
        let m = mant | 0x0080_0000;
        let shift = (14 - e) as u32; // 14..=24
        let half = (m >> shift) as u16;
        let remainder = m & ((1 << shift) - 1);
        let halfway = 1 << (shift - 1);
        let round_up = remainder > halfway || (remainder == halfway && (half & 1) == 1);
        return sign | (half + round_up as u16);
    }
    // Normal f16: top 10 mantissa bits with round-to-nearest-even; a rounding
    // carry propagates into the exponent through the u16 add (and to inf at the top).
    let half = ((e << 10) | (mant >> 13)) as u16;
    let remainder = mant & 0x1FFF;
    let round_up = remainder > 0x1000 || (remainder == 0x1000 && (half & 1) == 1);
    sign | (half + round_up as u16)
}

/// Range-sensor measurement type (uavcan.equipment.range_sensor.SensorType).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SensorType {
    /// SENSOR_TYPE_UNDEFINED (0).
    Undefined,
    /// SENSOR_TYPE_SONAR (1).
    Sonar,
    /// SENSOR_TYPE_LIDAR (2).
    Lidar,
    /// SENSOR_TYPE_RADAR (3).
    Radar,
    /// A value that the DSDL does not define, with its code.
    Reserved(u8),
}

impl SensorType {
    fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Undefined,
            1 => Self::Sonar,
            2 => Self::Lidar,
            3 => Self::Radar,
            other => Self::Reserved(other),
        }
    }

    /// The DSDL code of the sensor type, the inverse of the decode.
    pub fn code(&self) -> u8 {
        match self {
            Self::Undefined => 0,
            Self::Sonar => 1,
            Self::Lidar => 2,
            Self::Radar => 3,
            Self::Reserved(v) => *v,
        }
    }
}

/// Range-sensor reading quality (uavcan.equipment.range_sensor.ReadingType).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ReadingType {
    /// READING_TYPE_UNDEFINED (0): the range is not valid.
    Undefined,
    /// READING_TYPE_VALID_RANGE (1): the range is a measurement.
    ValidRange,
    /// READING_TYPE_TOO_CLOSE (2): the target is nearer than the minimum range.
    TooClose,
    /// READING_TYPE_TOO_FAR (3): the target is farther than the maximum range.
    TooFar,
    /// A value that the DSDL does not define, with its code.
    Reserved(u8),
}

impl ReadingType {
    fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Undefined,
            1 => Self::ValidRange,
            2 => Self::TooClose,
            3 => Self::TooFar,
            other => Self::Reserved(other),
        }
    }

    /// The DSDL code of the reading type, the inverse of the decode.
    pub fn code(&self) -> u8 {
        match self {
            Self::Undefined => 0,
            Self::ValidRange => 1,
            Self::TooClose => 2,
            Self::TooFar => 3,
            Self::Reserved(v) => *v,
        }
    }
}

/// Decoded rangefinder/LIDAR measurement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RangeMeasurement {
    /// Range to the target (m).
    pub range_m: f32,
    /// Kind of sensor that made the measurement.
    pub sensor_type: SensorType,
    /// Quality of the reading.
    pub reading_type: ReadingType,
    /// Sensor-node trigger-fired flag (bit 7 of the sensor_id field).
    pub trigger_fired: bool,
}

/// Decode `uavcan.equipment.range_sensor.Measurement` (15-byte fixed payload).
pub fn decode_range(payload: &[u8]) -> Option<RangeMeasurement> {
    if payload.len() < 15 {
        return None;
    }
    let sensor_id = payload[7];
    // byte 12 packs uint5 sensor_type then uint3 reading_type. libcanard fills
    // scalars MSB-first, so the field encoded first (sensor_type) takes the high
    // bits [7:3] and reading_type the low bits [2:0].
    let sensor_type = SensorType::from_u8((payload[12] >> 3) & 0x1F);
    let reading_type = ReadingType::from_u8(payload[12] & 0x07);
    Some(RangeMeasurement {
        range_m: f16_at(payload, 13),
        sensor_type,
        reading_type,
        trigger_fired: sensor_id & 0x80 != 0,
    })
}

/// Decoded raw air data (the fields the sensor node populates).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RawAirData {
    /// Differential pressure (Pa).
    pub differential_pressure_pa: f32,
    /// Static air temperature (°C), converted from the reported Kelvin.
    pub static_air_temp_c: f32,
}

/// Decode `uavcan.equipment.air_data.RawAirData`. The node fills differential
/// pressure (float32 Pa) and static air temperature (float16 K); other fields are
/// NaN. Needs the first 15 bytes (through static air temperature).
pub fn decode_raw_air_data(payload: &[u8]) -> Option<RawAirData> {
    if payload.len() < 15 {
        return None;
    }
    let differential_pressure_pa =
        f32::from_le_bytes([payload[5], payload[6], payload[7], payload[8]]);
    let static_air_temp_c = f16_at(payload, 13) - KELVIN_TO_CELSIUS;
    Some(RawAirData {
        differential_pressure_pa,
        static_air_temp_c,
    })
}

/// Decoded magnetic field vector, in microtesla (sensor frame).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MagneticField {
    /// Field on the X, Y and Z axes (µT).
    pub field_ut: [f32; 3],
}

/// Decode `uavcan.equipment.ahrs.MagneticFieldStrength` v1 (three float16 gauss).
pub fn decode_magnetic_field(payload: &[u8]) -> Option<MagneticField> {
    if payload.len() < 6 {
        return None;
    }
    Some(MagneticField {
        field_ut: [
            f16_at(payload, 0) * GAUSS_TO_UT,
            f16_at(payload, 2) * GAUSS_TO_UT,
            f16_at(payload, 4) * GAUSS_TO_UT,
        ],
    })
}

// --- uavcan.equipment.gnss.Fix2 (SPH-LIB-DEV-005) -----------------------------------
//
// The only sensor-node message whose fields are not byte-aligned. Bit offsets are
// named against the DSDL field order so the layout can be read off the definition:
// two uint56 timestamps, uint3 + void13, uint8 leap seconds, then the packed
// coordinate block, then byte-aligned velocity, then the packed status tail.

/// The node's own send time, on the node's time base rather than one the host node
/// shares, so it is not decoded. Named to keep the preamble's field order readable.
#[allow(dead_code)]
const FIX2_TIMESTAMP_BIT: usize = 0;
/// Time of the fix, in the standard [`FIX2_TIME_STANDARD_BIT`] names. Zero is
/// `uavcan.Timestamp`'s UNKNOWN.
const FIX2_GNSS_TIMESTAMP_BIT: usize = 56;
const FIX2_TIME_STANDARD_BIT: usize = 112;
/// After the void13 that pads the time standard out to a byte boundary.
const FIX2_LEAP_SECONDS_BIT: usize = 128;

/// Bit offset of `longitude_deg_1e8`; everything before it is fixed-width preamble.
const FIX2_LONGITUDE_BIT: usize = 136;
const FIX2_LATITUDE_BIT: usize = FIX2_LONGITUDE_BIT + 37;
const FIX2_HEIGHT_ELLIPSOID_BIT: usize = FIX2_LATITUDE_BIT + 37;
const FIX2_HEIGHT_MSL_BIT: usize = FIX2_HEIGHT_ELLIPSOID_BIT + 27;
/// NED velocity, three float32. Falls on byte 33, so it is read as bytes.
const FIX2_VELOCITY_BYTE: usize = (FIX2_HEIGHT_MSL_BIT + 27) / 8;
const FIX2_SATS_BIT: usize = (FIX2_VELOCITY_BYTE + 12) * 8;
const FIX2_STATUS_BIT: usize = FIX2_SATS_BIT + 6;
const FIX2_MODE_BIT: usize = FIX2_STATUS_BIT + 2;
const FIX2_SUB_MODE_BIT: usize = FIX2_MODE_BIT + 4;
const FIX2_COVARIANCE_LEN_BIT: usize = FIX2_SUB_MODE_BIT + 6;
/// The covariance array starts here, byte-aligned (bit 384).
const FIX2_COVARIANCE_BYTE: usize = (FIX2_COVARIANCE_LEN_BIT + 6) / 8;
/// Covariance element count that carries the per-axis variance diagonal.
const FIX2_COVARIANCE_DIAGONAL: u64 = 6;

/// GNSS fix quality (uavcan.equipment.gnss.Fix2.status, uint2 — all four defined).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FixStatus {
    /// STATUS_NO_FIX (0).
    NoFix,
    /// STATUS_TIME_ONLY (1): time, with no position.
    TimeOnly,
    /// STATUS_2D_FIX (2): horizontal position.
    Fix2D,
    /// STATUS_3D_FIX (3): horizontal position and height.
    Fix3D,
}

impl FixStatus {
    fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::TimeOnly,
            2 => Self::Fix2D,
            3 => Self::Fix3D,
            _ => Self::NoFix,
        }
    }

    /// A fix with a usable three-dimensional position.
    pub fn is_3d(&self) -> bool {
        matches!(self, Self::Fix3D)
    }
}

/// Time standard the fix timestamp is expressed in
/// (uavcan.equipment.gnss.Fix2.gnss_time_standard, uint3).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GnssTimeStandard {
    /// GNSS_TIME_STANDARD_NONE (0), or a reserved code: no time.
    None,
    /// GNSS_TIME_STANDARD_TAI (1).
    Tai,
    /// GNSS_TIME_STANDARD_UTC (2).
    Utc,
    /// GNSS_TIME_STANDARD_GPS (3).
    Gps,
}

impl GnssTimeStandard {
    /// Reserved encodings read as `None`: an unrecognised standard is a time the
    /// host node cannot place, which is the same answer as no time at all.
    fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Tai,
            2 => Self::Utc,
            3 => Self::Gps,
            _ => Self::None,
        }
    }
}

/// GNSS positioning mode (uavcan.equipment.gnss.Fix2.mode, uint4).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GnssMode {
    /// MODE_SINGLE (0): a single receiver, with no corrections.
    Single,
    /// MODE_DGPS (1): differential corrections.
    Dgps,
    /// MODE_RTK (2): real-time kinematic corrections.
    Rtk,
    /// MODE_PPP (3): precise point positioning.
    Ppp,
    /// A value that the DSDL does not define, with its code.
    Reserved(u8),
}

impl GnssMode {
    fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Single,
            1 => Self::Dgps,
            2 => Self::Rtk,
            3 => Self::Ppp,
            other => Self::Reserved(other),
        }
    }
}

/// Decoded GNSS fix. Coordinates stay in the DSDL's native degrees x 1e8 (~1.1 mm)
/// rather than being converted to float, which would throw away resolution the
/// geofence and the estimator's origin both depend on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GnssFix2 {
    /// Time of the fix in [`Self::gnss_time_standard`], microseconds on the Unix
    /// epoch. Zero is the DSDL's UNKNOWN; read it through [`Self::utc_time_us`]
    /// rather than directly.
    pub gnss_timestamp_us: u64,
    /// Time standard of [`Self::gnss_timestamp_us`].
    pub gnss_time_standard: GnssTimeStandard,
    /// GPS-UTC offset. Zero means the receiver has not reported one.
    pub num_leap_seconds: u8,
    /// Latitude (degrees x 1e8), from 37 bits.
    pub latitude_deg_1e8: i64,
    /// Longitude (degrees x 1e8), from 37 bits.
    pub longitude_deg_1e8: i64,
    /// Height above the ellipsoid (mm), from 27 bits.
    pub height_ellipsoid_mm: i32,
    /// Height above mean sea level (mm), from 27 bits.
    pub height_msl_mm: i32,
    /// Velocity in the NED frame (m/s).
    pub ned_velocity: [f32; 3],
    /// Satellites used in the solution, from 6 bits.
    pub sats_used: u8,
    /// Fix quality.
    pub status: FixStatus,
    /// Positioning mode.
    pub mode: GnssMode,
    /// Mode-dependent refinement (SBAS for DGPS, float/fixed for RTK).
    pub sub_mode: u8,
    /// Per-axis position variance N/E/D (m^2), from the covariance diagonal.
    pub position_variance_m2: Option<[f32; 3]>,
    /// Per-axis velocity variance N/E/D ((m/s)^2), from the covariance diagonal.
    pub velocity_variance_m2s2: Option<[f32; 3]>,
    /// Position dilution of precision.
    pub pdop: f32,
}

impl GnssFix2 {
    /// The pre-first-fix placeholder, for a const-initialised cache. Consumers gate
    /// on the receipt count, so this value is never read as a position.
    pub const fn empty() -> Self {
        Self {
            gnss_timestamp_us: 0,
            gnss_time_standard: GnssTimeStandard::None,
            num_leap_seconds: 0,
            latitude_deg_1e8: 0,
            longitude_deg_1e8: 0,
            height_ellipsoid_mm: 0,
            height_msl_mm: 0,
            ned_velocity: [0.0; 3],
            sats_used: 0,
            status: FixStatus::NoFix,
            mode: GnssMode::Single,
            sub_mode: 0,
            position_variance_m2: None,
            velocity_variance_m2s2: None,
            pdop: 0.0,
        }
    }

    /// The fix time as UTC microseconds on the Unix epoch, or `None` when the
    /// receiver has not supplied a time the host node can place exactly.
    ///
    /// Deliberately independent of [`Self::status`]: a receiver that has acquired
    /// time but not position reports `TimeOnly`, which is precisely the case this
    /// exists to serve, so gating on a positional fix would discard it.
    ///
    /// TAI is refused rather than approximated. Its offset from UTC is not
    /// `num_leap_seconds` but that plus a further ten seconds by convention, and a
    /// clock disciplined from a silently wrong constant is worse than one that was
    /// never set.
    ///
    /// @relation(SPH-LIB-DEV-005, scope=function)
    pub fn utc_time_us(&self) -> Option<u64> {
        if self.gnss_timestamp_us == 0 {
            return None;
        }
        match self.gnss_time_standard {
            GnssTimeStandard::Utc => Some(self.gnss_timestamp_us),
            // GPS runs ahead of UTC by the leap-second count, which the receiver has
            // to have told us; zero is "not reported", not "no offset".
            GnssTimeStandard::Gps if self.num_leap_seconds != 0 => Some(
                self.gnss_timestamp_us
                    .saturating_sub(self.num_leap_seconds as u64 * 1_000_000),
            ),
            _ => None,
        }
    }
}

/// Read `bits` (<= 64) bits at `bit_offset` as an unsigned scalar, in libcanard's
/// layout: the value's bytes are little-endian, but the bits within each byte are
/// laid out most-significant-first, and a trailing partial byte is left-aligned.
/// Returns `None` if the payload is too short, so the decoders are total.
pub(super) fn scalar_at(p: &[u8], bit_offset: usize, bits: u8) -> Option<u64> {
    let mut value = 0u64;
    let mut done = 0u8;
    while done < bits {
        // Each group is one byte of the little-endian value, read MSB-first.
        let take = if bits - done < 8 { bits - done } else { 8 };
        let mut group = 0u64;
        for k in 0..take {
            let bit = bit_offset + done as usize + k as usize;
            group = (group << 1) | ((p.get(bit >> 3)? >> (7 - (bit & 7))) & 1) as u64;
        }
        value |= group << done;
        done += take;
    }
    Some(value)
}

/// Read `bits` at `bit_offset` as a two's-complement signed scalar.
pub(super) fn signed_at(p: &[u8], bit_offset: usize, bits: u8) -> Option<i64> {
    let raw = scalar_at(p, bit_offset, bits)?;
    let shift = 64 - bits as u32;
    Some(((raw << shift) as i64) >> shift)
}

/// Write the low `bits` (<= 64) of `value` at `bit_offset` — the exact inverse of
/// [`scalar_at`], and kept beside it so the two layouts cannot drift apart.
///
/// Every writer of a sub-byte field goes through here, including the ESC
/// RawCommand encoder. A second spelling of the layout elsewhere is a second
/// chance to get it wrong, and it will only show on a field narrow enough that
/// the grouping matters.
pub(super) fn write_scalar_at(p: &mut [u8], bit_offset: usize, bits: u8, value: u64) -> Option<()> {
    let mut done = 0u8;
    while done < bits {
        let take = if bits - done < 8 { bits - done } else { 8 };
        // One byte of the little-endian value, laid down most-significant bit first.
        let group = (value >> done) & ((1u64 << take) - 1);
        for k in 0..take {
            let bit = bit_offset + done as usize + k as usize;
            let byte = p.get_mut(bit >> 3)?;
            let mask = 1u8 << (7 - (bit & 7));
            if (group >> (take - 1 - k)) & 1 != 0 {
                *byte |= mask;
            } else {
                *byte &= !mask;
            }
        }
        done += take;
    }
    Some(())
}

/// The little-endian float16 at byte `b`, or `None` if the payload is too short.
fn checked_f16_at(p: &[u8], b: usize) -> Option<f32> {
    Some(f16_to_f32(u16::from_le_bytes([*p.get(b)?, *p.get(b + 1)?])))
}

/// The little-endian float32 at byte `b`, or `None` if the payload is too short.
fn checked_f32_at(p: &[u8], b: usize) -> Option<f32> {
    Some(f32::from_le_bytes([
        *p.get(b)?,
        *p.get(b + 1)?,
        *p.get(b + 2)?,
        *p.get(b + 3)?,
    ]))
}

/// The three float32 NED velocity components of a Fix2 (m/s).
fn fix2_ned_velocity(payload: &[u8]) -> Option<[f32; 3]> {
    let mut ned_velocity = [0.0f32; 3];
    for (i, v) in ned_velocity.iter_mut().enumerate() {
        *v = checked_f32_at(payload, FIX2_VELOCITY_BYTE + 4 * i)?;
    }
    Some(ned_velocity)
}

/// The six float16 elements of a Fix2 covariance diagonal: position N/E/D, then
/// velocity N/E/D.
fn fix2_covariance_diagonal(payload: &[u8]) -> Option<[f32; 6]> {
    let mut variance = [0.0f32; 6];
    for (i, v) in variance.iter_mut().enumerate() {
        *v = checked_f16_at(payload, FIX2_COVARIANCE_BYTE + 2 * i)?;
    }
    Some(variance)
}

/// Decode `uavcan.equipment.gnss.Fix2`.
///
/// The covariance array is a packed representation whose meaning depends on its
/// length; the six-element diagonal (position N/E/D then velocity N/E/D) is what
/// the AP_Periph sensor node broadcasts. Any other length leaves the variances
/// `None` rather than guessing at a layout — an unknown uncertainty is reported as
/// unknown, not as zero.
///
/// The spec-maximum Fix2 (36 covariance elements plus an ECEF block, 222 bytes)
/// exceeds the transfer reassembler's payload bound and never completes; the node
/// emits a fixed 62 bytes.
pub fn decode_gnss_fix2(payload: &[u8]) -> Option<GnssFix2> {
    let gnss_timestamp_us = scalar_at(payload, FIX2_GNSS_TIMESTAMP_BIT, 56)?;
    let gnss_time_standard =
        GnssTimeStandard::from_u8(scalar_at(payload, FIX2_TIME_STANDARD_BIT, 3)? as u8);
    let num_leap_seconds = scalar_at(payload, FIX2_LEAP_SECONDS_BIT, 8)? as u8;

    let longitude_deg_1e8 = signed_at(payload, FIX2_LONGITUDE_BIT, 37)?;
    let latitude_deg_1e8 = signed_at(payload, FIX2_LATITUDE_BIT, 37)?;
    let height_ellipsoid_mm = signed_at(payload, FIX2_HEIGHT_ELLIPSOID_BIT, 27)? as i32;
    let height_msl_mm = signed_at(payload, FIX2_HEIGHT_MSL_BIT, 27)? as i32;
    let ned_velocity = fix2_ned_velocity(payload)?;

    let sats_used = scalar_at(payload, FIX2_SATS_BIT, 6)? as u8;
    let status = FixStatus::from_u8(scalar_at(payload, FIX2_STATUS_BIT, 2)? as u8);
    let mode = GnssMode::from_u8(scalar_at(payload, FIX2_MODE_BIT, 4)? as u8);
    let sub_mode = scalar_at(payload, FIX2_SUB_MODE_BIT, 6)? as u8;
    let covariance_len = scalar_at(payload, FIX2_COVARIANCE_LEN_BIT, 6)?;

    let diagonal = covariance_len == FIX2_COVARIANCE_DIAGONAL;
    let variance = if diagonal {
        fix2_covariance_diagonal(payload)?
    } else {
        [0.0f32; 6]
    };
    // Reading pdop past the array bounds-checks whatever length was declared.
    let pdop = checked_f16_at(payload, FIX2_COVARIANCE_BYTE + 2 * covariance_len as usize)?;

    Some(GnssFix2 {
        gnss_timestamp_us,
        gnss_time_standard,
        num_leap_seconds,
        latitude_deg_1e8,
        longitude_deg_1e8,
        height_ellipsoid_mm,
        height_msl_mm,
        ned_velocity,
        sats_used,
        status,
        mode,
        sub_mode,
        position_variance_m2: diagonal.then_some([variance[0], variance[1], variance[2]]),
        velocity_variance_m2s2: diagonal.then_some([variance[3], variance[4], variance[5]]),
        pdop,
    })
}

/// uavcan.equipment.esc.Status data-type id (broadcast, ~per-ESC telemetry).
pub const ESC_STATUS_ID: u16 = 1034;
/// esc.Status signature — seeds the multi-frame transfer CRC (14-byte payload).
pub const ESC_STATUS_SIGNATURE: u64 = 0xA9AF_28AE_A2FB_B254;

/// Decoded esc.Status telemetry from one ESC.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EscStatus {
    /// Errors that the ESC has counted since its start.
    pub error_count: u32,
    /// Bus voltage (V).
    pub voltage: f32,
    /// Bus current (A); negative = regenerative braking.
    pub current: f32,
    /// ESC temperature (°C), converted from the reported Kelvin.
    pub temperature_c: f32,
    /// Rotational speed (RPM); negative = reverse.
    pub rpm: i32,
    /// ESC index (matches the RawCommand array position).
    pub esc_index: u8,
}

/// Decode `uavcan.equipment.esc.Status`. The prefix is byte-aligned (error_count
/// u32, voltage/current/temperature float16), then a bit-packed tail (int18 rpm,
/// uint7 power, uint5 esc_index). libcanard fills scalars MSB-first, so the tail is
/// a big-endian bit stream: the first-encoded field's most-significant bit sits at
/// the highest bit of the lowest byte.
pub fn decode_esc_status(payload: &[u8]) -> Option<EscStatus> {
    if payload.len() < 14 {
        return None;
    }
    let error_count = u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]);
    let voltage = f16_at(payload, 4);
    let current = f16_at(payload, 6);
    let temperature_c = f16_at(payload, 8) - KELVIN_TO_CELSIUS;
    // int18 rpm. A scalar wider than a byte is laid out byte-wise LITTLE-endian —
    // byte 10 is the low 8 bits, byte 11 the next 8, byte 12 bits [7:6] the top 2 —
    // even though the bits *within* each byte run MSB-first. The two rules are
    // separate and only the second applies to a field packed inside one byte.
    let rpm = signed_at(payload, 10 * 8, 18)? as i32;
    let esc_index = (payload[13] >> 2) & 0x1F;
    Some(EscStatus {
        error_count,
        voltage,
        current,
        temperature_c,
        rpm,
        esc_index,
    })
}

// f16<->f32 are pure bit manipulation and would make good Kani round-trip targets, but the
// subnormal-normalisation loop in f16_to_f32 terminates only because the mantissa is
// non-zero — a precondition CBMC's unwinding check does not propagate, so it treats the loop
// as potentially unbounded and no finite `#[kani::unwind]` discharges it. The codec is
// covered by the host tests instead. `decode_gnss_fix2` reads float16 covariance elements
// and so inherits that limitation; its bit reader, which is where an out-of-bounds read
// could hide, is proven separately below.

#[cfg(kani)]
mod proofs;

#[cfg(test)]
mod tests;
