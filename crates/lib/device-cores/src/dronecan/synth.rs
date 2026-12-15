// @relation(SPH-LIB-DEV-006, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Synthesis of the sensor-node broadcasts the host node decodes, for bench injection
//! (SPH-LIB-DEV-006).
//!
//! The range, raw air data and magnetic field encoders are the ones that a node sends with
//! ([`super::broadcast`]), so the bench injects the bytes that a node sends.
//!
//! Every encoder here is the exact inverse of the decoder beside it in
//! [`super::messages`], takes the same struct that decoder returns, and is verified
//! both by round-tripping through it and against a golden payload from the
//! encoder that dronecan_dsdlc generates from the DroneCAN DSDL. That pairing is
//! the point: a decoder tested only against a payload that a person derived by
//! hand can agree with a wrong layout.
//!
//! Compiled only with the `synth` feature, so a fielded image cannot fabricate a
//! sensor reading.
//!

pub use super::broadcast::{
    encode_magnetic_field, encode_range, encode_raw_air_data, MAGNETIC_FIELD_LEN, RANGE_LEN,
    RAW_AIR_DATA_LEN,
};
use super::messages::{
    f32_to_f16, write_scalar_at, EscStatus, FixStatus, GnssFix2, GnssMode, GnssTimeStandard,
};
use super::FrameBuf;

/// Wire length of `uavcan.equipment.gnss.Fix2` as the sensor node emits it: the
/// six-element covariance diagonal and no ECEF block.
pub const GNSS_FIX2_LEN: usize = 62;
/// `uavcan.equipment.esc.Status`, fixed.
pub const ESC_STATUS_LEN: usize = 14;

/// The longest payload any encoder here produces, for a caller sizing one buffer.
pub const MAX_SYNTH_LEN: usize = GNSS_FIX2_LEN;

fn put_f32(out: &mut [u8], at: usize, v: f32) -> Option<()> {
    out.get_mut(at..at + 4)?.copy_from_slice(&v.to_le_bytes());
    Some(())
}

fn put_f16(out: &mut [u8], at: usize, v: f32) -> Option<()> {
    out.get_mut(at..at + 2)?
        .copy_from_slice(&f32_to_f16(v).to_le_bytes());
    Some(())
}

fn status_code(s: FixStatus) -> u64 {
    match s {
        FixStatus::NoFix => 0,
        FixStatus::TimeOnly => 1,
        FixStatus::Fix2D => 2,
        FixStatus::Fix3D => 3,
    }
}

fn time_standard_code(s: GnssTimeStandard) -> u64 {
    match s {
        GnssTimeStandard::None => 0,
        GnssTimeStandard::Tai => 1,
        GnssTimeStandard::Utc => 2,
        GnssTimeStandard::Gps => 3,
    }
}

fn mode_code(m: GnssMode) -> u64 {
    match m {
        GnssMode::Single => 0,
        GnssMode::Dgps => 1,
        GnssMode::Rtk => 2,
        GnssMode::Ppp => 3,
        GnssMode::Reserved(v) => v as u64,
    }
}

/// Encode a GNSS fix. The node's own send timestamp is left zero — the host node does
/// not read it, and a synthesised message should not imply a time base it does not
/// share — but the fix time, its standard, and the leap-second count are written,
/// so a bench fix can carry an absolute time or withhold one. Writes the
/// six-element covariance diagonal when both variance sets are present, and
/// declares an empty array when either is absent, which is what makes "a fix whose
/// uncertainty cannot be interpreted" reachable from the bench.
///
/// @relation(SPH-LIB-DEV-006, scope=function)
pub fn encode_gnss_fix2(f: &GnssFix2, out: &mut [u8]) -> Option<usize> {
    let cov = f.position_variance_m2.zip(f.velocity_variance_m2s2);
    let n_cov = if cov.is_some() { 6 } else { 0 };
    let len = 48 + 2 * n_cov + 2;
    out.get_mut(..len)?.fill(0);

    put_fix2_time_and_position(f, out)?;
    for (i, v) in f.ned_velocity.iter().enumerate() {
        put_f32(out, 33 + 4 * i, *v)?;
    }
    put_fix2_status(f, n_cov, out)?;
    if let Some((pos, vel)) = cov {
        for (i, v) in pos.iter().chain(vel.iter()).enumerate() {
            put_f16(out, 48 + 2 * i, *v)?;
        }
    }
    put_f16(out, 48 + 2 * n_cov, f.pdop)?;
    Some(len)
}

/// Write the fix time, its standard, the leap-second count and the packed coordinate
/// block of a Fix2.
fn put_fix2_time_and_position(f: &GnssFix2, out: &mut [u8]) -> Option<()> {
    write_scalar_at(out, 56, 56, f.gnss_timestamp_us)?;
    write_scalar_at(out, 112, 3, time_standard_code(f.gnss_time_standard))?;
    write_scalar_at(out, 128, 8, f.num_leap_seconds as u64)?;
    write_scalar_at(out, 136, 37, f.longitude_deg_1e8 as u64)?;
    write_scalar_at(out, 136 + 37, 37, f.latitude_deg_1e8 as u64)?;
    write_scalar_at(out, 210, 27, f.height_ellipsoid_mm as u64)?;
    write_scalar_at(out, 237, 27, f.height_msl_mm as u64)
}

/// Write the packed status tail of a Fix2: satellites, status, mode, sub-mode and the
/// covariance element count `n_cov`.
fn put_fix2_status(f: &GnssFix2, n_cov: usize, out: &mut [u8]) -> Option<()> {
    write_scalar_at(out, 360, 6, f.sats_used as u64)?;
    write_scalar_at(out, 366, 2, status_code(f.status))?;
    write_scalar_at(out, 368, 4, mode_code(f.mode))?;
    write_scalar_at(out, 372, 6, f.sub_mode as u64)?;
    write_scalar_at(out, 378, 6, n_cov as u64)
}

/// Encode ESC telemetry. `rpm` is an `int18` spanning three bytes — the field whose
/// byte order this module exists to keep honest.
///
/// @relation(SPH-LIB-DEV-006, scope=function)
pub fn encode_esc_status(s: &EscStatus, out: &mut [u8]) -> Option<usize> {
    out.get_mut(..ESC_STATUS_LEN)?.fill(0);
    out[0..4].copy_from_slice(&s.error_count.to_le_bytes());
    put_f16(out, 4, s.voltage)?;
    put_f16(out, 6, s.current)?;
    put_f16(out, 8, s.temperature_c + 273.15)?;
    write_scalar_at(out, 80, 18, s.rpm as u64)?;
    // uint7 power_rating_pct sits between rpm and the index; the host node ignores it.
    write_scalar_at(out, 105, 5, s.esc_index as u64)?;
    Some(ESC_STATUS_LEN)
}

// --- Transfer-layer faults (SPH-LIB-DEV-006) -----------------------------------------
//
// Applied to an already-framed transfer, which is the only place several of these
// are reachable: a real node cannot be asked to emit a wrong toggle bit or a bad
// transfer CRC, and CAN's own framing would not carry one if it could. These are
// what make the reassembler's rejection paths testable on a bench rather than only
// under a model checker.

/// A corruption to apply to a framed transfer before it is ingested.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Send the transfer intact.
    None,
    /// Flip a bit in the transfer CRC carried by the first frame. Multi-frame only —
    /// a single-frame transfer has no CRC to corrupt.
    CorruptCrc,
    /// Omit one frame from the middle of the transfer.
    DropFrame(usize),
    /// Flip the toggle bit on one frame, which is how a duplicated or reordered
    /// frame presents to the reassembler.
    FlipToggle(usize),
    /// Send every frame but the last, so the transfer never completes.
    DropLast,
}

/// Toggle bit within the tail byte.
const TAIL_TOGGLE: u8 = 1 << 5;

/// Apply `fault` to `frames[..n]` in place, returning how many frames to ingest.
///
/// Returns `None` when the fault cannot be applied to this transfer — corrupting a
/// CRC that a single-frame transfer does not carry, or naming a frame that is not
/// there. That is reported rather than silently degraded to a clean injection,
/// because "the fault I asked for did not happen" and "the fault happened and was
/// tolerated" are the two answers a bench must never confuse.
///
/// @relation(SPH-LIB-DEV-006, scope=function)
pub fn apply_fault(frames: &mut [FrameBuf], n: usize, fault: Fault) -> Option<usize> {
    if n == 0 || n > frames.len() {
        return None;
    }
    match fault {
        Fault::None => Some(n),
        Fault::CorruptCrc => {
            // The CRC is the first two payload bytes of the first frame, and only
            // exists when the transfer spans more than one.
            if n < 2 {
                return None;
            }
            frames[0].data[0] ^= 0xFF;
            Some(n)
        }
        Fault::DropFrame(i) => {
            if i >= n || n < 2 {
                return None;
            }
            for k in i..n - 1 {
                frames[k] = frames[k + 1];
            }
            Some(n - 1)
        }
        Fault::FlipToggle(i) => {
            if i >= n {
                return None;
            }
            let last = frames[i].len as usize;
            if last == 0 {
                return None;
            }
            frames[i].data[last - 1] ^= TAIL_TOGGLE;
            Some(n)
        }
        Fault::DropLast => {
            if n < 2 {
                return None;
            }
            Some(n - 1)
        }
    }
}

#[cfg(test)]
mod tests;
