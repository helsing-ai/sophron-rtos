// @relation(SPH-PORT-112, SPH-PORT-115, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the statement of the hardware safety mechanisms.

use super::{Mechanism, MechanismTest, mechanisms_are_complete};

const TESTED: Mechanism = Mechanism {
    name: "ECC of the SRAM",
    faults: "single-bit and double-bit errors of a read",
    reaction: "a double-bit error commands the safe state; a single-bit error is counted",
    test: MechanismTest::StartUp("an injection of a single-bit and a double-bit error"),
    fault_path_us: 10,
    pin_signal_us: Some(5_000),
};

const UNTESTED: Mechanism = Mechanism {
    test: MechanismTest::None("the chip has no means to inject an ECC error"),
    pin_signal_us: None,
    ..TESTED
};

/// @relation(SPH-PORT-112, SPH-PORT-115, scope=function, role=Verifies)
#[test]
fn a_mechanism_is_complete_only_with_each_fact_stated() {
    assert!(TESTED.is_complete());
    assert!(
        UNTESTED.is_complete(),
        "a chip with no fault pin states none"
    );
    for incomplete in [
        Mechanism { name: "", ..TESTED },
        Mechanism {
            faults: "",
            ..TESTED
        },
        Mechanism {
            reaction: "",
            ..TESTED
        },
        Mechanism {
            test: MechanismTest::StartUp(""),
            ..TESTED
        },
        Mechanism {
            test: MechanismTest::None(""),
            ..TESTED
        },
        Mechanism {
            fault_path_us: 0,
            ..TESTED
        },
        Mechanism {
            pin_signal_us: Some(0),
            ..TESTED
        },
    ] {
        assert!(!incomplete.is_complete(), "{incomplete:?}");
    }
}

/// @relation(SPH-PORT-112, scope=function, role=Verifies)
#[test]
fn a_list_is_complete_when_each_mechanism_is_complete() {
    assert!(mechanisms_are_complete(&[]), "a chip with no mechanism");
    assert!(mechanisms_are_complete(&[TESTED, UNTESTED]));
    let incomplete = Mechanism {
        fault_path_us: 0,
        ..UNTESTED
    };
    assert!(!mechanisms_are_complete(&[TESTED, incomplete]));
    assert!(!mechanisms_are_complete(&[incomplete, TESTED]));
}
