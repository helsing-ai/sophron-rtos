// @relation(DEMO-U5-IOT-008, DEMO-U5-IOT-009, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

fn text_of(line: &mut Line) -> &str {
    core::str::from_utf8(line.end()).expect("ASCII")
}

/// A value has two decimal places, rounded, with a sign only when it is negative.
/// @relation(DEMO-U5-IOT-008, scope=function, role=Verifies)
#[test]
fn a_value_has_two_decimal_places() {
    let cases: [(f32, &str); 7] = [
        (9.81, "9.81\n"),
        (-0.004, "0.00\n"),
        (-0.006, "-0.01\n"),
        (101_325.0, "101325.00\n"),
        (-12.345, "-12.35\n"),
        (0.0, "0.00\n"),
        (4915.2, "4915.20\n"),
    ];
    for (value, expected) in cases {
        let mut line = Line::new("");
        line.fixed(value);
        assert_eq!(text_of(&mut line), expected, "{value}");
    }
}

/// A value that is not finite, or too large for the form, gives a word that the bench refuses.
/// @relation(DEMO-U5-IOT-008, scope=function, role=Verifies)
#[test]
fn a_value_that_does_not_fit_gives_a_word() {
    for (value, expected) in [
        (f32::NAN, "nan\n"),
        (f32::INFINITY, "nan\n"),
        (1e9, "big\n"),
    ] {
        let mut line = Line::new("");
        line.fixed(value);
        assert_eq!(text_of(&mut line), expected);
    }
}

/// A counter is decimal and an address is two hexadecimal digits with a prefix.
/// @relation(DEMO-U5-IOT-009, scope=function, role=Verifies)
#[test]
fn a_counter_is_decimal_and_an_address_is_hexadecimal() {
    let mut line = Line::new("n ");
    line.decimal(0)
        .byte(b' ')
        .decimal(u32::MAX)
        .byte(b' ')
        .hex_byte(0x1E);
    assert_eq!(text_of(&mut line), "n 0 4294967295 0x1e\n");
}

/// A line that would pass its length is cut, and still ends inside the buffer.
/// @relation(DEMO-U5-IOT-008, scope=function, role=Verifies)
#[test]
fn a_long_line_is_cut() {
    let mut line = Line::new("");
    for _ in 0..200 {
        line.byte(b'x');
    }
    assert_eq!(line.end().len(), LINE_BYTES);
}
