// @relation(SPH-LIB-DEV-007, SPH-LIB-DEV-008, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

/// The 11-bit channel unpack never indexes out of bounds for any 22-byte payload —
/// the worst-case read is index 21 (< RC_PAYLOAD_BYTES), the non-obvious bound the
/// bit arithmetic must satisfy. Covers `ticks_to_us` transitively (no overflow).
/// @relation(SPH-LIB-DEV-007, scope=function, role=Verifies)
#[kani::proof]
fn crsf_unpack_channels_no_panic() {
    let payload: [u8; RC_PAYLOAD_BYTES] = kani::any();
    let _ = unpack_channels(&payload);
}

/// `decode` never panics on a full-length frame body: the split, the CRC loop, the
/// frame-type match, the length checks, and the RC-channel unpack are all in-bounds. A
/// 24-byte body is the RC_CHANNELS_PACKED length (type + 22 + crc), so this drives the
/// unpack path too. A fixed length keeps every loop constant-bounded (CBMC cannot bound
/// the streaming `push`, whose `decode(&buf[2..total])` slice length is data-dependent).
/// @relation(SPH-LIB-DEV-007, scope=function, role=Verifies)
#[kani::proof]
fn crsf_decode_no_panic() {
    let body: [u8; 24] = kani::any();
    let _ = decode(&body);
}

/// The envelope never overruns its buffer and states its own length correctly, for
/// any payload the builders can hand it. The length byte is what a receiver
/// resynchronises on, so a frame that disagrees with it desynchronises the link
/// rather than being dropped. The longest payload the set produces is used, which is
/// the case that would overrun if any of the arithmetic were off by one.
/// @relation(SPH-LIB-DEV-008, scope=function, role=Verifies)
#[kani::proof]
fn crsf_build_fits_and_states_its_length() {
    let payload: [u8; MAX_TELEM_FRAME - 4] = kani::any();
    let f = build(kani::any(), &payload);
    assert!(f.len() <= MAX_TELEM_FRAME);
    assert_eq!(f.bytes()[1] as usize, f.len() - 2);
}

/// The scaled builders never panic and always fit, for any input including the
/// non-finite ones. This is the property the saturating casts exist to give: an
/// estimate that has diverged, a fix that is nonsense, or a pack reporting an
/// impossible voltage reaches the display as an extreme rather than halting the
/// board or wrapping into a plausible value of the wrong sign.
/// @relation(SPH-LIB-DEV-008, scope=function, role=Verifies)
#[kani::proof]
fn crsf_scaled_frames_fit() {
    assert!(attitude(kani::any(), kani::any(), kani::any()).len() <= MAX_TELEM_FRAME);
    assert!(vario(kani::any()).len() <= MAX_TELEM_FRAME);
    assert!(baro_altitude(kani::any(), kani::any()).len() <= MAX_TELEM_FRAME);
    assert!(battery(kani::any(), kani::any(), kani::any(), kani::any()).len() <= MAX_TELEM_FRAME);
    let f = gps(&GpsFix {
        lat_deg_1e8: kani::any(),
        lon_deg_1e8: kani::any(),
        ground_speed_m_s: kani::any(),
        track_deg: kani::any(),
        altitude_msl_mm: kani::any(),
        sats: kani::any(),
    });
    assert_eq!(f.len(), PAYLOAD_GPS + 4);
}

/// A folded track is a heading: in range for any input, non-finite included, so the
/// unsigned centidegree field never receives something that saturates to a bearing
/// the vehicle is not on.
/// @relation(SPH-LIB-DEV-008, scope=function, role=Verifies)
#[kani::proof]
fn crsf_wrap_360_is_in_range() {
    let d = wrap_360(kani::any());
    assert!((0.0..=360.0).contains(&d));
}
