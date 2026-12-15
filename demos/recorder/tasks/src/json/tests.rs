// @relation(DEMO-HOST-005, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the JSON text of an attitude message.

use super::*;

#[test]
fn attitude_is_written_as_json_with_signed_decimals() {
    let sample = Attitude {
        sequence: 7,
        time_us: 70_000,
        quaternion: [999_950, -10_000, 0, 1_000_000],
    };
    let mut buffer = [0u8; MAX_JSON];
    let len = attitude(&sample, &mut buffer).expect("fits");
    assert_eq!(
        core::str::from_utf8(&buffer[..len]).expect("text"),
        r#"{"sequence":7,"time_us":70000,"w":0.999950,"x":-0.010000,"y":0.000000,"z":1.000000}"#
    );
}

#[test]
fn the_longest_sample_fits() {
    let sample = Attitude {
        sequence: u32::MAX,
        time_us: u64::MAX,
        quaternion: [i32::MIN; 4],
    };
    let mut buffer = [0u8; MAX_JSON];
    assert!(attitude(&sample, &mut buffer).is_ok());
}
