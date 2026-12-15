// @relation(SPH-SHIM-059, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the comparison of the PMSAv8 region registers with the region plan.
#![allow(
    clippy::expect_used,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_arch_armv8m::{MpuRegion, encode_region, holds_region};
use hs_sophron_table::{REGION_EXECUTE, REGION_READ, REGION_WRITE, RegionEntry};

const DATA: RegionEntry = RegionEntry {
    base: 0x3001_0000,
    size: 0x1000,
    attributes: REGION_READ | REGION_WRITE,
};

/// @relation(SPH-SHIM-059, scope=function, role=Verifies)
#[test]
fn a_programmed_region_holds() {
    let read = encode_region(&DATA).expect("the region encodes");
    assert!(holds_region(Some(&DATA), read));
}

/// Each bit of RBAR and of RLAR that differs from the written value is a difference from the plan.
/// @relation(SPH-SHIM-059, scope=function, role=Verifies)
#[test]
fn each_changed_bit_is_a_difference() {
    let read = encode_region(&DATA).expect("the region encodes");
    for bit in 0..32 {
        let rbar = MpuRegion {
            rbar: read.rbar ^ (1 << bit),
            rlar: read.rlar,
        };
        assert!(!holds_region(Some(&DATA), rbar), "RBAR bit {bit}");
        let rlar = MpuRegion {
            rbar: read.rbar,
            rlar: read.rlar ^ (1 << bit),
        };
        assert!(!holds_region(Some(&DATA), rlar), "RLAR bit {bit}");
    }
}

/// A slot with no region holds when it is disabled, and not when it is enabled.
/// @relation(SPH-SHIM-059, scope=function, role=Verifies)
#[test]
fn a_slot_with_no_region_holds_only_when_disabled() {
    let enabled = encode_region(&DATA).expect("the region encodes");
    assert!(!holds_region(None, enabled));
    let disabled = MpuRegion {
        rbar: enabled.rbar,
        rlar: enabled.rlar & !1,
    };
    assert!(holds_region(None, disabled));
}

/// A region that the layer cannot encode is never programmed, so the registers never hold it.
/// @relation(SPH-SHIM-059, scope=function, role=Verifies)
#[test]
fn a_region_that_does_not_encode_never_holds() {
    let odd = RegionEntry {
        base: 0x3001_0010,
        size: 0x100,
        attributes: REGION_READ | REGION_EXECUTE,
    };
    assert!(!holds_region(Some(&odd), MpuRegion { rbar: 0, rlar: 0 }));
}
