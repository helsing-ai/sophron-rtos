// @relation(SPH-LIB-DEV-007, SPH-LIB-DEV-008, SPH-LIB-DEV-001, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! CRSF (Crossfire / ExpressLRS) RC receiver protocol codec.
//!
//! A streaming, runtime-agnostic parser and a set of telemetry frame builders:
//! bytes are pushed in as they arrive from the receiver UART and a decoded packet
//! is returned once a complete, CRC-validated frame of a known type is assembled;
//! frames going the other way are built here and handed to the platform glue to
//! write. It carries no bus or concurrency types (SPH-LIB-DEV-001); the glue owns the UART.
//!
//! Frame layout: `[addr][len][type][payload...][crc8]`, where `len` counts
//! `type + payload + crc`, so the whole frame is `2 + len` bytes. The CRC is
//! CRC-8/DVB-S2 (poly 0xD5) over `type + payload`. Channel values come from
//! RC_CHANNELS_PACKED (16 channels x 11 bits, LSB-first); link quality and RSSI
//! come from LINK_STATISTICS. Telemetry payloads are big-endian, unlike the packed
//! channels.
//!
//! The builders take physical units and do their own scaling and saturation, so the
//! awkward cases — a position below the datum, a heading past a full turn, a value
//! that will not fit the field the protocol gives it — are decided here where a host
//! test reaches them rather than at each call site.

//
// CRSF is a receive-only streaming protocol with no device register to probe, so
// it does not implement the register-based `Sensor` contract; the platform glue
// drives `CrsfParser` directly and publishes its decoded stream.

/// CRSF device address for frames addressed to the flight controller.
pub const ADDRESS_FLIGHT_CONTROLLER: u8 = 0xC8;

/// Position, ground track, and satellite count.
pub const FRAMETYPE_GPS: u8 = 0x02;
/// Vertical speed on its own.
pub const FRAMETYPE_VARIO: u8 = 0x07;
/// Pack voltage, current, consumed charge, and remaining capacity.
pub const FRAMETYPE_BATTERY_SENSOR: u8 = 0x08;
/// Altitude above the start point, with vertical speed alongside it.
pub const FRAMETYPE_BARO_ALTITUDE: u8 = 0x09;
/// Uplink RSSI and link quality of the receiver.
pub const FRAMETYPE_LINK_STATISTICS: u8 = 0x14;
/// Sixteen RC channels, packed at 11 bits each.
pub const FRAMETYPE_RC_CHANNELS_PACKED: u8 = 0x16;
/// Euler attitude, pitch first.
pub const FRAMETYPE_ATTITUDE: u8 = 0x1E;
/// Free-text mode, shown to the pilot as-is.
pub const FRAMETYPE_FLIGHT_MODE: u8 = 0x21;

const MAX_FRAME: usize = 64; // addr + len + up to 62 (type+payload+crc)
const MIN_LEN: u8 = 2; // type + crc, no payload
const MAX_LEN: u8 = (MAX_FRAME - 2) as u8;

const RC_CHANNELS: usize = 16;
const RC_PAYLOAD_BYTES: usize = 22; // 16 channels x 11 bits
const LINK_STATS_BYTES: usize = 10;

/// Number of RC channels in a packed frame.
pub const CHANNEL_COUNT: u8 = RC_CHANNELS as u8;

/// Link statistics from a LINK_STATISTICS frame.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct LinkStats {
    /// Uplink RSSI magnitude in dBm (e.g. 80 means -80 dBm).
    pub uplink_rssi_dbm: u8,
    /// Uplink link quality, 0-100 %.
    pub uplink_link_quality: u8,
}

impl LinkStats {
    /// Map link quality (0-100) onto the RC input rssi scale (0-254,
    /// 255 = unknown). Link quality is the most robust health signal CRSF gives.
    pub fn rssi_0_254(&self) -> u8 {
        let lq = self.uplink_link_quality.min(100) as u16;
        (lq * 254 / 100) as u8
    }
}

/// A decoded CRSF packet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Packet {
    /// 16 RC channels in PWM microseconds.
    RcChannels([u16; RC_CHANNELS]),
    /// Receiver link statistics.
    LinkStatistics(LinkStats),
}

/// CRC-8/DVB-S2 (poly 0xD5), as used by CRSF over type + payload.
fn crc8_dvb_s2(mut crc: u8, byte: u8) -> u8 {
    crc ^= byte;
    let mut i = 0;
    while i < 8 {
        crc = if crc & 0x80 != 0 {
            (crc << 1) ^ 0xD5
        } else {
            crc << 1
        };
        i += 1;
    }
    crc
}

/// Convert a CRSF 11-bit channel tick to PWM microseconds, per the TBS scale
/// `(tick - 992) * 5 / 8 + 1500` (172 -> 988 us, 992 -> 1500 us, 1811 -> 2011 us).
fn ticks_to_us(tick: u16) -> u16 {
    ((tick as i32 - 992) * 5 / 8 + 1500) as u16
}

/// Unpack 16 little-endian 11-bit channels into PWM microseconds.
fn unpack_channels(payload: &[u8; RC_PAYLOAD_BYTES]) -> [u16; RC_CHANNELS] {
    let mut out = [0u16; RC_CHANNELS];
    let mut bit = 0usize;
    let mut c = 0usize;
    while c < RC_CHANNELS {
        let byte = bit / 8;
        let off = bit % 8;
        let mut v = (payload[byte] as u32) >> off;
        v |= (payload[byte + 1] as u32) << (8 - off);
        if off > 5 {
            v |= (payload[byte + 2] as u32) << (16 - off);
        }
        out[c] = ticks_to_us((v & 0x7FF) as u16);
        bit += 11;
        c += 1;
    }
    out
}

/// Decode a complete, length-validated frame body `[type, payload..., crc]`.
/// Returns `None` for a bad CRC or an unrecognised/short frame type.
fn decode(body: &[u8]) -> Option<Packet> {
    // body = type + payload + crc; CRC covers type + payload.
    let (data, crc) = body.split_at(body.len() - 1);
    let mut computed = 0u8;
    for &b in data {
        computed = crc8_dvb_s2(computed, b);
    }
    if computed != crc[0] {
        return None;
    }
    let frame_type = data[0];
    let payload = &data[1..];
    match frame_type {
        FRAMETYPE_RC_CHANNELS_PACKED if payload.len() == RC_PAYLOAD_BYTES => {
            let mut p = [0u8; RC_PAYLOAD_BYTES];
            p.copy_from_slice(payload);
            Some(Packet::RcChannels(unpack_channels(&p)))
        }
        FRAMETYPE_LINK_STATISTICS if payload.len() == LINK_STATS_BYTES => {
            Some(Packet::LinkStatistics(LinkStats {
                uplink_rssi_dbm: payload[0],
                uplink_link_quality: payload[2],
            }))
        }
        _ => None,
    }
}

/// Streaming CRSF frame assembler. Push received bytes; a [`Packet`] is returned
/// when a complete CRC-valid frame of a known type completes. Framing errors
/// reset the assembler (a framed receiver resynchronises on the next idle gap).
pub struct CrsfParser {
    buf: [u8; MAX_FRAME],
    len: usize,
}

impl Default for CrsfParser {
    fn default() -> Self {
        Self::new()
    }
}

impl CrsfParser {
    /// An assembler with no bytes held, waiting for an address byte.
    pub const fn new() -> Self {
        Self {
            buf: [0; MAX_FRAME],
            len: 0,
        }
    }

    /// Push one received byte. Returns a decoded packet when a frame completes.
    pub fn push(&mut self, byte: u8) -> Option<Packet> {
        if self.len >= MAX_FRAME {
            self.len = 0;
        }
        self.buf[self.len] = byte;
        self.len += 1;

        // Sync on the address byte.
        if self.len == 1 {
            if self.buf[0] != ADDRESS_FLIGHT_CONTROLLER {
                self.len = 0;
            }
            return None;
        }
        // Validate the length byte.
        if self.len == 2 {
            let l = self.buf[1];
            if !(MIN_LEN..=MAX_LEN).contains(&l) {
                self.len = 0;
            }
            return None;
        }
        // Wait for the whole frame.
        let total = 2 + self.buf[1] as usize;
        if self.len < total {
            return None;
        }
        let packet = decode(&self.buf[2..total]);
        self.len = 0;
        packet
    }

    /// Push a slice, returning the last packet decoded (later frames supersede
    /// earlier ones within the slice, matching the latest-sample cache model).
    pub fn push_bytes(&mut self, bytes: &[u8]) -> Option<Packet> {
        let mut last = None;
        for &b in bytes {
            if let Some(p) = self.push(b) {
                last = Some(p);
            }
        }
        last
    }
}

/// Longest flight-mode string the protocol carries, including its terminator.
pub const FLIGHT_MODE_LEN: usize = 16;

/// Largest telemetry frame the builders emit: addr + len + type + payload + crc, with
/// the flight-mode string the longest payload of the set (the 15-byte GPS frame is next).
pub const MAX_TELEM_FRAME: usize = FLIGHT_MODE_LEN + 4;

const PAYLOAD_GPS: usize = 15;
const PAYLOAD_VARIO: usize = 2;
const PAYLOAD_BATTERY: usize = 8;
const PAYLOAD_BARO_ALTITUDE: usize = 4;
const PAYLOAD_ATTITUDE: usize = 6;

/// Consumed charge is a 24-bit field; a longer flight than the pack supports still has
/// to report something rather than wrap to nothing.
const MAX_USED_MAH: u32 = 0x00FF_FFFF;

/// The offset the GPS frame's unsigned altitude field carries, so a position up to a
/// kilometre below the datum still encodes.
const GPS_ALTITUDE_OFFSET_M: i32 = 1000;

/// A built telemetry frame, ready to write to the receiver UART.
///
/// Owns its buffer so a caller holds no borrow of the state the frame was built from —
/// the transmit path reads several shared caches and must not keep any of them locked
/// across a DMA write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TelemFrame {
    buf: [u8; MAX_TELEM_FRAME],
    len: usize,
}

impl TelemFrame {
    /// The frame on the wire.
    pub fn bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }

    /// The length of the frame on the wire, in bytes.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether the frame holds no bytes.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

/// Wrap a payload in the CRSF envelope. A payload longer than the buffer is truncated
/// rather than refused: every caller below passes a fixed-size array or a string it has
/// already bounded, so the clamp is a bound the type system cannot state, not a case.
fn build(frame_type: u8, payload: &[u8]) -> TelemFrame {
    let n = payload.len().min(MAX_TELEM_FRAME - 4);
    let mut buf = [0u8; MAX_TELEM_FRAME];
    buf[0] = ADDRESS_FLIGHT_CONTROLLER;
    buf[1] = (n + 2) as u8; // type + payload + crc
    buf[2] = frame_type;
    buf[3..3 + n].copy_from_slice(&payload[..n]);
    let mut crc = crc8_dvb_s2(0, frame_type);
    for &b in &payload[..n] {
        crc = crc8_dvb_s2(crc, b);
    }
    buf[3 + n] = crc;
    TelemFrame { buf, len: 4 + n }
}

/// Scale a float into an `i16` field. A float-to-integer cast saturates at the bounds
/// and maps NaN to zero, so an implausible input reaches the display as an extreme or a
/// zero instead of wrapping to a plausible-looking value of the wrong sign.
fn scaled_i16(v: f32, scale: f32) -> i16 {
    (v * scale) as i16
}

/// Scale a float into a `u16` field, on the same saturating cast. Negative inputs land
/// at zero, which is the only thing an unsigned field can say about them.
fn scaled_u16(v: f32, scale: f32) -> u16 {
    (v * scale) as u16
}

/// The GNSS fix that a GPS frame carries, in the units of the GNSS receiver.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GpsFix {
    /// Latitude, in hundred-millionths of a degree.
    pub lat_deg_1e8: i64,
    /// Longitude, in hundred-millionths of a degree.
    pub lon_deg_1e8: i64,
    /// Ground speed, in m/s.
    pub ground_speed_m_s: f32,
    /// Ground track, in degrees.
    pub track_deg: f32,
    /// Altitude above mean sea level, in millimetres.
    pub altitude_msl_mm: i32,
    /// The number of satellites in the fix.
    pub sats: u8,
}

/// Position, ground speed, track, altitude, and satellite count.
///
/// Latitude and longitude are taken in the GNSS receiver's own hundred-millionths of a
/// degree and reduced to the ten-millionths the frame carries, so the value crosses one
/// integer division rather than a float wide enough to hold it. Altitude arrives in
/// millimetres above mean sea level for the same reason.
///
/// Track is normalised onto a single turn: a source free to report -170 degrees or 400
/// would otherwise saturate the unsigned field at one end and wrap at the other, and
/// both read as a confident heading.
///
/// @relation(SPH-LIB-DEV-008, scope=function)
pub fn gps(fix: &GpsFix) -> TelemFrame {
    let mut p = [0u8; PAYLOAD_GPS];
    p[0..4].copy_from_slice(&degrees_1e7(fix.lat_deg_1e8).to_be_bytes());
    p[4..8].copy_from_slice(&degrees_1e7(fix.lon_deg_1e8).to_be_bytes());
    // m/s to km/h in tenths: 3.6 for the unit, 10 for the scale.
    p[8..10].copy_from_slice(&scaled_u16(fix.ground_speed_m_s, 36.0).to_be_bytes());
    p[10..12].copy_from_slice(&scaled_u16(wrap_360(fix.track_deg), 100.0).to_be_bytes());
    let altitude = (fix.altitude_msl_mm / 1000 + GPS_ALTITUDE_OFFSET_M).clamp(0, u16::MAX as i32);
    p[12..14].copy_from_slice(&(altitude as u16).to_be_bytes());
    p[14] = fix.sats;
    build(FRAMETYPE_GPS, &p)
}

/// Reduce the DSDL's hundred-millionths of a degree to the frame's ten-millionths.
/// A well-formed fix is far inside the field; the clamp bounds a malformed one.
fn degrees_1e7(deg_1e8: i64) -> i32 {
    (deg_1e8 / 10).clamp(i32::MIN as i64, i32::MAX as i64) as i32
}

/// Fold an angle onto 0..360. A non-finite input folds to zero: there is no heading it
/// could mean. The fold is a subtraction of whole turns rather than a remainder, and the
/// result is clamped, so an input large enough to exhaust the turn count still lands in
/// range instead of leaving the field to a saturating cast.
fn wrap_360(deg: f32) -> f32 {
    if !deg.is_finite() {
        return 0.0;
    }
    let turns = (deg / 360.0) as i32;
    let d = deg - turns as f32 * 360.0;
    let d = if d < 0.0 { d + 360.0 } else { d };
    d.clamp(0.0, 360.0)
}

/// Vertical speed on its own, for transmitters that show a variometer.
///
/// @relation(SPH-LIB-DEV-008, scope=function)
pub fn vario(vertical_speed_m_s: f32) -> TelemFrame {
    let mut p = [0u8; PAYLOAD_VARIO];
    p.copy_from_slice(&scaled_i16(vertical_speed_m_s, 100.0).to_be_bytes());
    build(FRAMETYPE_VARIO, &p)
}

/// Pack voltage, current, consumed charge, and remaining capacity.
///
/// The remaining percentage is clamped rather than trusted: it is an interpolation
/// between two configured voltages, and a pack outside them would otherwise report
/// past full or wrap below empty.
///
/// @relation(SPH-LIB-DEV-008, scope=function)
pub fn battery(volts: f32, amps: f32, used_mah: u32, remaining_pct: u8) -> TelemFrame {
    let mut p = [0u8; PAYLOAD_BATTERY];
    p[0..2].copy_from_slice(&scaled_u16(volts, 10.0).to_be_bytes());
    p[2..4].copy_from_slice(&scaled_u16(amps, 10.0).to_be_bytes());
    let used = used_mah.min(MAX_USED_MAH).to_be_bytes();
    p[4..7].copy_from_slice(&used[1..4]);
    p[7] = remaining_pct.min(100);
    build(FRAMETYPE_BATTERY_SENSOR, &p)
}

/// Altitude above the start point, with vertical speed alongside it.
///
/// The altitude field is unsigned, so a vehicle below where it started reads as zero.
/// Vertical speed rides in the same frame and is signed, which is what a descent from
/// below the datum shows up in.
///
/// @relation(SPH-LIB-DEV-008, scope=function)
pub fn baro_altitude(altitude_m: f32, vertical_speed_m_s: f32) -> TelemFrame {
    let mut p = [0u8; PAYLOAD_BARO_ALTITUDE];
    p[0..2].copy_from_slice(&scaled_u16(altitude_m, 10.0).to_be_bytes());
    p[2..4].copy_from_slice(&scaled_i16(vertical_speed_m_s, 100.0).to_be_bytes());
    build(FRAMETYPE_BARO_ALTITUDE, &p)
}

/// Euler attitude in radians. Pitch leads on the wire, ahead of roll and yaw.
///
/// @relation(SPH-LIB-DEV-008, scope=function)
pub fn attitude(roll_rad: f32, pitch_rad: f32, yaw_rad: f32) -> TelemFrame {
    let mut p = [0u8; PAYLOAD_ATTITUDE];
    p[0..2].copy_from_slice(&scaled_i16(pitch_rad, 10_000.0).to_be_bytes());
    p[2..4].copy_from_slice(&scaled_i16(roll_rad, 10_000.0).to_be_bytes());
    p[4..6].copy_from_slice(&scaled_i16(yaw_rad, 10_000.0).to_be_bytes());
    build(FRAMETYPE_ATTITUDE, &p)
}

/// The mode string, null-terminated. Longer strings are cut at the last character
/// boundary that fits, so a truncated multi-byte character never reaches the wire.
///
/// @relation(SPH-LIB-DEV-008, scope=function)
pub fn flight_mode(mode: &str) -> TelemFrame {
    let mut n = mode.len().min(FLIGHT_MODE_LEN - 1);
    while n > 0 && !mode.is_char_boundary(n) {
        n -= 1;
    }
    let mut p = [0u8; FLIGHT_MODE_LEN];
    p[..n].copy_from_slice(&mode.as_bytes()[..n]);
    build(FRAMETYPE_FLIGHT_MODE, &p[..n + 1])
}

// Bounded model-checking proofs (Kani, HA-PANIC-EVIDENCE): the CRSF path parses untrusted UART
// bytes, so the property is "never panics / no out-of-bounds on any input".
#[cfg(kani)]
mod proofs;

#[cfg(test)]
mod tests;
