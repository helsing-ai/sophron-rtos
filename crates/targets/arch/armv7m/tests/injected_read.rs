// @relation(SPH-ARCH-V7M-022, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the clear of the BusFault status that the injected read set, and of the refusal of an
//! unaligned address (SPH-ARCH-V7M-022).
#![allow(missing_docs, reason = "test code")]

use hs_sophron_arch_armv7m::{bus_fault_status_set, injection_aligned};

/// The injected read accepts three word addresses, and refuses each address that is not a multiple
/// of 4, in each of the three positions.
/// @relation(SPH-ARCH-V7M-022, scope=function, role=Verifies)
#[test]
fn the_injected_read_refuses_an_unaligned_address() {
    let (control, word) = (0x4050_C000, 0x2040_0000);
    assert!(injection_aligned(control, word, control));
    for offset in 1..4 {
        assert!(
            !injection_aligned(control + offset, word, control),
            "{offset}"
        );
        assert!(
            !injection_aligned(control, word + offset, control),
            "{offset}"
        );
        assert!(
            !injection_aligned(control, word, control + offset),
            "{offset}"
        );
    }
}

const PRECISERR: u32 = 1 << 9;
const BFARVALID: u32 = 1 << 15;
const IACCVIOL: u32 = 1;
const UNDEFINSTR: u32 = 1 << 16;

/// The clear takes each bit of BFSR that the read set: PRECISERR and BFARVALID of a precise bus
/// error.
/// @relation(SPH-ARCH-V7M-022, scope=function, role=Verifies)
#[test]
fn the_clear_takes_the_bus_fault_status_of_the_read() {
    assert_eq!(
        bus_fault_status_set(0, PRECISERR | BFARVALID),
        PRECISERR | BFARVALID
    );
    assert_eq!(bus_fault_status_set(0, 0), 0, "a read with no bus error");
}

/// The clear keeps each bit that was set before the read, and each bit outside BFSR, so that it
/// changes no status that other code recorded.
/// @relation(SPH-ARCH-V7M-022, scope=function, role=Verifies)
#[test]
fn the_clear_keeps_the_status_of_other_faults() {
    let before = PRECISERR | BFARVALID;
    assert_eq!(
        bus_fault_status_set(before, before),
        0,
        "set before the read"
    );
    assert_eq!(
        bus_fault_status_set(0, IACCVIOL | UNDEFINSTR),
        0,
        "outside BFSR"
    );
    assert_eq!(
        bus_fault_status_set(PRECISERR, PRECISERR | BFARVALID),
        BFARVALID
    );
}
