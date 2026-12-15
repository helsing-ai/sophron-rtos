// @relation(SPH-SHIM-059, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the comparison of the PMSAv7 region registers with the region plan.
#![allow(
    clippy::expect_used,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_arch_armv7m::{CachePolicy, MpuRegion, encode_region_with, holds_region};
use hs_sophron_table::{REGION_EXECUTE, REGION_READ, REGION_WRITE, RegionEntry};

const DATA: RegionEntry = RegionEntry {
    base: 0x2000_1000,
    size: 0x1000,
    attributes: REGION_READ | REGION_WRITE,
};

/// The registers as the processor gives them after the layer writes `region` to `slot`: RBAR
/// without VALID.
fn as_read(slot: u8, region: &RegionEntry, policy: CachePolicy) -> MpuRegion {
    let written = encode_region_with(slot, region, policy).expect("the region encodes");
    MpuRegion {
        rbar: written.rbar & !(1 << 4),
        rasr: written.rasr,
    }
}

/// @relation(SPH-SHIM-059, scope=function, role=Verifies)
#[test]
fn a_programmed_region_holds() {
    for policy in [CachePolicy::WriteThrough, CachePolicy::WriteBack] {
        for slot in [0, 7, 15] {
            let read = as_read(slot, &DATA, policy);
            assert!(holds_region(slot, Some(&DATA), policy, read));
        }
    }
}

/// Each bit of RBAR and of RASR that differs from the written value is a difference from the plan.
/// @relation(SPH-SHIM-059, scope=function, role=Verifies)
#[test]
fn each_changed_bit_is_a_difference() {
    let policy = CachePolicy::WriteThrough;
    let read = as_read(3, &DATA, policy);
    for bit in 0..32 {
        let rasr = MpuRegion {
            rbar: read.rbar,
            rasr: read.rasr ^ (1 << bit),
        };
        assert!(
            !holds_region(3, Some(&DATA), policy, rasr),
            "RASR bit {bit}"
        );
        let rbar = MpuRegion {
            rbar: read.rbar ^ (1 << bit),
            rasr: read.rasr,
        };
        assert!(
            !holds_region(3, Some(&DATA), policy, rbar),
            "RBAR bit {bit}"
        );
    }
}

/// The region of another slot, or the region with another cache policy, does not hold.
/// @relation(SPH-SHIM-059, scope=function, role=Verifies)
#[test]
fn a_region_of_another_slot_or_policy_does_not_hold() {
    let read = as_read(2, &DATA, CachePolicy::WriteThrough);
    assert!(!holds_region(
        3,
        Some(&DATA),
        CachePolicy::WriteThrough,
        read
    ));
    assert!(!holds_region(2, Some(&DATA), CachePolicy::WriteBack, read));
}

/// A slot with no region holds when it is disabled, whatever its base, and not when it is enabled.
/// @relation(SPH-SHIM-059, scope=function, role=Verifies)
#[test]
fn a_slot_with_no_region_holds_only_when_disabled() {
    let policy = CachePolicy::WriteThrough;
    let disabled = MpuRegion {
        rbar: 0x2000_1000 | 4,
        rasr: 0,
    };
    assert!(holds_region(4, None, policy, disabled));
    let enabled = as_read(4, &DATA, policy);
    assert!(!holds_region(4, None, policy, enabled));
}

/// A region that the layer cannot encode is never programmed, so the registers never hold it.
/// @relation(SPH-SHIM-059, scope=function, role=Verifies)
#[test]
fn a_region_that_does_not_encode_never_holds() {
    let odd = RegionEntry {
        base: 0x2000_1000,
        size: 0x1800,
        attributes: REGION_READ | REGION_EXECUTE,
    };
    let any = MpuRegion { rbar: 0, rasr: 0 };
    assert!(!holds_region(0, Some(&odd), CachePolicy::WriteThrough, any));
}
