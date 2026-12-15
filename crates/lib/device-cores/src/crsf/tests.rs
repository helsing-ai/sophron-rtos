// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

/// Build a packed RC_CHANNELS payload from 16 raw 11-bit ticks (test inverse
/// of unpack_channels).
fn pack_channels(ticks: &[u16; RC_CHANNELS]) -> [u8; RC_PAYLOAD_BYTES] {
    let mut out = [0u8; RC_PAYLOAD_BYTES];
    let mut bit = 0usize;
    for &t in ticks {
        let v = (t & 0x7FF) as u32;
        let mut n = 0;
        while n < 11 {
            if v & (1 << n) != 0 {
                out[(bit + n) / 8] |= 1 << ((bit + n) % 8);
            }
            n += 1;
        }
        bit += 11;
    }
    out
}

/// Wrap a type + payload into a full CRSF frame with a valid CRC. Uses std
/// Vec — the crate builds with std under `cargo test`.
fn frame(frame_type: u8, payload: &[u8]) -> Vec<u8> {
    let mut v = Vec::new();
    let len = (payload.len() + 2) as u8; // type + payload + crc
    v.push(ADDRESS_FLIGHT_CONTROLLER);
    v.push(len);
    v.push(frame_type);
    v.extend_from_slice(payload);
    let mut crc = 0u8;
    crc = crc8_dvb_s2(crc, frame_type);
    for &b in payload {
        crc = crc8_dvb_s2(crc, b);
    }
    v.push(crc);
    v
}

/// A mid-stick packed frame decodes to ~1500 us on every channel.
/// @relation(SPH-LIB-DEV-007, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn rc_channels_midstick() {
    let payload = pack_channels(&[992; RC_CHANNELS]);
    let f = frame(FRAMETYPE_RC_CHANNELS_PACKED, &payload);
    let mut p = CrsfParser::new();
    let pkt = p.push_bytes(&f).expect("frame");
    match pkt {
        Packet::RcChannels(ch) => {
            for (i, &us) in ch.iter().enumerate() {
                assert!((1499..=1501).contains(&us), "ch{i}={us}");
            }
        }
        _ => panic!("wrong packet"),
    }
}

/// Channel endpoints map to the calibrated ~988 / ~2011 us range.
/// @relation(SPH-LIB-DEV-007, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn rc_channels_endpoints() {
    let mut ticks = [992u16; RC_CHANNELS];
    ticks[0] = 172;
    ticks[1] = 1811;
    let f = frame(FRAMETYPE_RC_CHANNELS_PACKED, &pack_channels(&ticks));
    let mut p = CrsfParser::new();
    match p.push_bytes(&f).expect("frame") {
        Packet::RcChannels(ch) => {
            assert_eq!(ch[0], 988);
            assert_eq!(ch[1], 2011);
            assert_eq!(ch[2], 1500);
        }
        _ => panic!("wrong packet"),
    }
}

/// LINK_STATISTICS decodes RSSI/LQ and maps LQ onto the 0-254 rssi scale.
/// @relation(SPH-LIB-DEV-007, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn link_statistics() {
    let mut payload = [0u8; LINK_STATS_BYTES];
    payload[0] = 80; // -80 dBm
    payload[2] = 100; // 100% LQ
    let f = frame(FRAMETYPE_LINK_STATISTICS, &payload);
    let mut p = CrsfParser::new();
    match p.push_bytes(&f).expect("frame") {
        Packet::LinkStatistics(s) => {
            assert_eq!(s.uplink_rssi_dbm, 80);
            assert_eq!(s.uplink_link_quality, 100);
            assert_eq!(s.rssi_0_254(), 254);
        }
        _ => panic!("wrong packet"),
    }
}

/// A corrupted CRC byte is rejected (no packet emitted).
/// @relation(SPH-LIB-DEV-007, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn bad_crc_rejected() {
    let mut f = frame(
        FRAMETYPE_RC_CHANNELS_PACKED,
        &pack_channels(&[992; RC_CHANNELS]),
    );
    let last = f.len() - 1;
    f[last] ^= 0xFF; // wreck the CRC
    let mut p = CrsfParser::new();
    assert_eq!(p.push_bytes(&f), None);
}

/// Bytes split across pushes assemble into one packet only when complete, and
/// leading garbage before the sync byte is discarded.
/// @relation(SPH-LIB-DEV-007, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn streaming_and_resync() {
    let f = frame(
        FRAMETYPE_RC_CHANNELS_PACKED,
        &pack_channels(&[992; RC_CHANNELS]),
    );
    let mut p = CrsfParser::new();
    // Garbage that is not the sync byte is dropped.
    assert_eq!(p.push(0x00), None);
    assert_eq!(p.push(0xFF), None);
    // Feed the real frame one byte at a time; only the final byte yields it.
    for &b in &f[..f.len() - 1] {
        assert_eq!(p.push(b), None);
    }
    assert!(matches!(
        p.push(f[f.len() - 1]),
        Some(Packet::RcChannels(_))
    ));
}

// --- Telemetry frame builders (SPH-LIB-DEV-008) -------------------------------------
//
// The builders are checked against byte-exact expectations rather than against a
// decoder of their own: a round trip through code written from the same reading of
// the protocol agrees with itself whatever that reading was, and what the transmitter
// does with these bytes is the thing under test. The envelope of each is cross-checked
// against `frame` above, which computes the CRC independently of `build`.

/// Assert a built frame carries the expected type and payload, with the envelope and
/// CRC the independent `frame` helper produces for the same bytes.
fn assert_frame(built: &TelemFrame, frame_type: u8, payload: &[u8]) {
    assert_eq!(
        built.bytes(),
        frame(frame_type, payload),
        "type {frame_type:#04x}"
    );
    assert_eq!(built.len(), payload.len() + 4);
    assert!(!built.is_empty());
}

/// A GPS fix encodes degrees at 1e7, speed in km/h tenths, track in centidegrees, and
/// altitude offset by a kilometre.
/// @relation(SPH-LIB-DEV-008, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn gps_frame() {
    // 51.4778 N, 0.0015 W — degrees carried as the receiver's 1e8 units.
    let f = gps(&GpsFix {
        lat_deg_1e8: 5_147_780_000,
        lon_deg_1e8: -1_500_000,
        ground_speed_m_s: 25.0,
        track_deg: 90.0,
        altitude_msl_mm: 105_000,
        sats: 14,
    });
    let mut want = [0u8; 15];
    want[0..4].copy_from_slice(&514_778_000i32.to_be_bytes());
    want[4..8].copy_from_slice(&(-150_000i32).to_be_bytes());
    want[8..10].copy_from_slice(&900u16.to_be_bytes()); // 25 m/s = 90.0 km/h
    want[10..12].copy_from_slice(&9000u16.to_be_bytes()); // 90.00 deg
    want[12..14].copy_from_slice(&1105u16.to_be_bytes()); // 105 m + 1000
    want[14] = 14;
    assert_frame(&f, FRAMETYPE_GPS, &want);
}

/// A position below the datum still encodes, down to the offset; further below floors
/// at zero rather than wrapping the unsigned field to a great height.
/// @relation(SPH-LIB-DEV-008, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn gps_altitude_below_datum() {
    let at_altitude = |altitude_msl_mm| {
        gps(&GpsFix {
            altitude_msl_mm,
            ..GpsFix::default()
        })
    };
    let below = at_altitude(-500_000); // 500 m below MSL
    assert_eq!(&below.bytes()[15..17], &500u16.to_be_bytes());
    let far_below = at_altitude(-2_000_000); // 2 km below, past the offset
    assert_eq!(&far_below.bytes()[15..17], &0u16.to_be_bytes());
}

/// Track is folded onto a single turn, so a source reporting a signed bearing or more
/// than a full turn does not saturate or wrap the field.
/// @relation(SPH-LIB-DEV-008, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn gps_track_is_folded() {
    let track_of = |deg: f32| {
        let f = gps(&GpsFix {
            track_deg: deg,
            ..GpsFix::default()
        });
        u16::from_be_bytes([f.bytes()[13], f.bytes()[14]])
    };
    assert_eq!(track_of(-90.0), 27000); // 270 deg
    assert_eq!(track_of(450.0), 9000); // 90 deg
    assert_eq!(track_of(359.99), 35999);
    assert_eq!(track_of(f32::NAN), 0);
    assert_eq!(track_of(f32::INFINITY), 0);
}

/// Attitude puts pitch first on the wire, ahead of roll and yaw.
/// @relation(SPH-LIB-DEV-008, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn attitude_frame_orders_pitch_first() {
    let f = attitude(0.1, -0.2, 1.5);
    let mut want = [0u8; 6];
    want[0..2].copy_from_slice(&(-2000i16).to_be_bytes()); // pitch
    want[2..4].copy_from_slice(&1000i16.to_be_bytes()); // roll
    want[4..6].copy_from_slice(&15000i16.to_be_bytes()); // yaw
    assert_frame(&f, FRAMETYPE_ATTITUDE, &want);
}

/// An angle too large for the field saturates rather than wrapping, so a diverged
/// estimate reads as pinned instead of as level.
/// @relation(SPH-LIB-DEV-008, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn attitude_saturates() {
    let f = attitude(100.0, -100.0, f32::NAN);
    assert_eq!(&f.bytes()[3..5], &i16::MIN.to_be_bytes()); // pitch -100 rad
    assert_eq!(&f.bytes()[5..7], &i16::MAX.to_be_bytes()); // roll +100 rad
    assert_eq!(&f.bytes()[7..9], &0i16.to_be_bytes()); // yaw NaN
}

/// The battery frame packs consumed charge into 24 bits and bounds the percentage.
/// @relation(SPH-LIB-DEV-008, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn battery_frame() {
    let f = battery(24.6, 13.2, 1234, 87);
    let mut want = [0u8; 8];
    want[0..2].copy_from_slice(&246u16.to_be_bytes());
    want[2..4].copy_from_slice(&132u16.to_be_bytes());
    want[4..7].copy_from_slice(&[0x00, 0x04, 0xD2]); // 1234 mAh
    want[7] = 87;
    assert_frame(&f, FRAMETYPE_BATTERY_SENSOR, &want);
}

/// Consumed charge past the 24-bit field and a percentage past full are both bounded.
/// @relation(SPH-LIB-DEV-008, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn battery_fields_are_bounded() {
    let f = battery(0.0, 0.0, u32::MAX, 255);
    assert_eq!(&f.bytes()[7..10], &[0xFF, 0xFF, 0xFF]);
    assert_eq!(f.bytes()[10], 100);
}

/// The variometer and altitude frames agree on vertical speed in cm/s, and the
/// unsigned altitude floors at zero below the start point.
/// @relation(SPH-LIB-DEV-008, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn vario_and_baro_altitude() {
    assert_frame(&vario(-2.5), FRAMETYPE_VARIO, &(-250i16).to_be_bytes());

    let mut want = [0u8; 4];
    want[0..2].copy_from_slice(&1234u16.to_be_bytes()); // 123.4 m
    want[2..4].copy_from_slice(&(-250i16).to_be_bytes());
    assert_frame(&baro_altitude(123.4, -2.5), FRAMETYPE_BARO_ALTITUDE, &want);

    let below = baro_altitude(-10.0, -2.5);
    assert_eq!(&below.bytes()[3..5], &0u16.to_be_bytes());
    assert_eq!(&below.bytes()[5..7], &(-250i16).to_be_bytes());
}

/// The mode string is null-terminated and carries only what was given.
/// @relation(SPH-LIB-DEV-008, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn flight_mode_frame() {
    assert_frame(&flight_mode("MANU*"), FRAMETYPE_FLIGHT_MODE, b"MANU*\0");
    assert_frame(&flight_mode(""), FRAMETYPE_FLIGHT_MODE, b"\0");
}

/// An over-long string is cut to fit, and a cut that would land inside a multi-byte
/// character moves back to the boundary rather than emitting half of one.
/// @relation(SPH-LIB-DEV-008, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn flight_mode_truncates_on_a_char_boundary() {
    let long = flight_mode("ABCDEFGHIJKLMNOPQRSTUVWXYZ");
    assert_frame(&long, FRAMETYPE_FLIGHT_MODE, b"ABCDEFGHIJKLMNO\0");

    // Seven 2-byte characters fill 14 of the 15 available bytes; the eighth does not
    // fit, so the cut lands at 14 rather than splitting it.
    let wide = flight_mode("αβγδεζηθ");
    assert_eq!(wide.len(), 14 + 1 + 4);
    let payload = &wide.bytes()[3..wide.len() - 1];
    assert_eq!(payload.last(), Some(&0));
    core::str::from_utf8(&payload[..payload.len() - 1]).expect("cut on a boundary");
}

/// Every builder stays inside the buffer the transmit path sizes against.
/// @relation(SPH-LIB-DEV-008, SPH-LIB-DEV-001, scope=function, role=Verifies)
#[test]
fn every_frame_fits_the_bound() {
    let built = [
        gps(&GpsFix {
            lat_deg_1e8: i64::MAX,
            lon_deg_1e8: i64::MIN,
            ground_speed_m_s: f32::MAX,
            track_deg: f32::MAX,
            altitude_msl_mm: i32::MIN,
            sats: 255,
        }),
        vario(f32::MIN),
        battery(f32::MAX, f32::MIN, u32::MAX, 255),
        baro_altitude(f32::MAX, f32::MIN),
        attitude(f32::MAX, f32::MIN, f32::NAN),
        flight_mode("a string comfortably longer than the field"),
    ];
    for f in &built {
        assert!(f.len() <= MAX_TELEM_FRAME, "{} bytes", f.len());
        // The length byte counts type + payload + crc, which is the frame less its
        // address and length bytes. A receiver that disagrees resynchronises.
        assert_eq!(f.bytes()[1] as usize, f.len() - 2);
        assert_eq!(f.bytes()[0], ADDRESS_FLIGHT_CONTROLLER);
    }
}
