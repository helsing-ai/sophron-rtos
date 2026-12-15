// @relation(SPH-CHIP-U5-027, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

/// PG2 to PG15 are the VDDIO2 pins, and no other pin is (RM0456, section 10.4.5).
/// @relation(SPH-CHIP-U5-027, scope=function, role=Verifies)
#[test]
fn the_vddio2_pins_are_pg2_to_pg15() {
    for number in 0..16 {
        let pin = Pin { port: 6, number };
        assert_eq!(is_vddio2_pin(pin), number >= 2, "PG{number}");
    }
    for port in [0, 5, 7, 8] {
        assert!(!is_vddio2_pin(Pin { port, number: 2 }), "port {port}");
    }
    assert!(!is_vddio2_pin(Pin {
        port: 6,
        number: 16
    }));
}

/// The isolation ends only when a pin of a task is a VDDIO2 pin.
/// @relation(SPH-CHIP-U5-027, scope=function, role=Verifies)
#[test]
fn the_isolation_ends_only_for_a_vddio2_pin_of_a_task() {
    let pg2 = Pin { port: 6, number: 2 };
    let pg1 = Pin { port: 6, number: 1 };
    let pe11 = Pin {
        port: 4,
        number: 11,
    };
    assert!(uses_vddio2(&[pe11, pg2]));
    assert!(!uses_vddio2(&[pe11, pg1]));
    assert!(!uses_vddio2(&[]));
}

/// The bits of the sequence are those of RM0456, sections 10.10.5 and 10.10.16, and the wait for
/// the supply has a bound.
/// @relation(SPH-CHIP-U5-027, scope=function, role=Verifies)
#[test]
fn the_bits_and_the_bound_of_the_sequence() {
    assert_eq!(SVMCR_IO2SV, 1 << 29);
    assert_eq!(SVMCR_IO2VMEN, 1 << 25);
    assert_eq!(SVMSR_VDDIO2RDY, 1 << 25);
    const { assert!(VDDIO2_POLLS > 0 && VDDIO2_POLLS <= 1_000_000) };
}
