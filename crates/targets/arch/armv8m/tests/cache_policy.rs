// @relation(SPH-ARCH-V8M-019, SPH-ARCH-V8M-007, SPH-SHIM-034, SPH-SHIM-059, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the cache policy of task code (SPH-ARCH-V8M-019), against the MAIR encoding of the
//! ARMv8-M Architecture Reference Manual (D1.2.100): 0x44 is normal memory, outer and inner not
//! cached; 0xAA is normal memory, outer and inner write-through, read allocation, no write
//! allocation, non-transient.
#![allow(
    clippy::expect_used,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_arch_armv8m::{
    ATTR_CODE_WRITE_THROUGH, ATTR_DEVICE, ATTR_NORMAL, CachePolicy, MAIR0, MpuRegion,
    encode_region, encode_region_with, holds_region_with,
};
use hs_sophron_table::{REGION_DEVICE, REGION_EXECUTE, REGION_READ, REGION_WRITE, RegionEntry};

const CODE: RegionEntry = RegionEntry {
    base: 0x0C02_0000,
    size: 0x1000,
    attributes: REGION_READ | REGION_EXECUTE,
};

fn attribute_index(encoded: MpuRegion) -> u32 {
    (encoded.rlar >> 1) & 0b111
}

/// Each policy, with the attribute index that it gives task code. The match has no wildcard, so a
/// new policy fails to build until this test states its attribute.
/// @relation(SPH-ARCH-V8M-019, scope=function, role=Verifies)
#[test]
fn each_policy_gives_task_code_its_attribute() {
    for policy in [CachePolicy::NotCached, CachePolicy::WriteThrough] {
        let encoded = encode_region_with(&CODE, policy).expect("the region encodes");
        match policy {
            CachePolicy::NotCached => assert_eq!(attribute_index(encoded), ATTR_NORMAL),
            CachePolicy::WriteThrough => {
                assert_eq!(attribute_index(encoded), ATTR_CODE_WRITE_THROUGH)
            }
        }
    }
}

/// MAIR0 holds 0x44 for normal memory, 0x00 for device memory and 0xAA for task code that is
/// write-through.
/// @relation(SPH-ARCH-V8M-019, SPH-ARCH-V8M-007, scope=function, role=Verifies)
#[test]
fn the_attributes_are_in_mair0() {
    let byte = |index: u32| (MAIR0 >> (8 * index)) & 0xFF;
    assert_eq!(byte(ATTR_NORMAL), 0x44, "normal memory, not cached");
    assert_eq!(byte(ATTR_DEVICE), 0x00, "device-nGnRnE");
    assert_eq!(
        byte(ATTR_CODE_WRITE_THROUGH),
        0xAA,
        "write-through, read allocation"
    );
}

/// The policy applies only to a region that is normal memory, executable and not writable. Data, a
/// writable executable region and device memory keep their attribute.
/// @relation(SPH-ARCH-V8M-019, scope=function, role=Verifies)
#[test]
fn the_policy_changes_no_other_region() {
    let others = [
        REGION_READ,
        REGION_READ | REGION_WRITE,
        REGION_READ | REGION_WRITE | REGION_EXECUTE,
        REGION_READ | REGION_DEVICE,
        REGION_READ | REGION_EXECUTE | REGION_DEVICE,
    ];
    for attributes in others {
        let region = RegionEntry { attributes, ..CODE };
        let plain = encode_region(&region).expect("the region encodes");
        let with =
            encode_region_with(&region, CachePolicy::WriteThrough).expect("the region encodes");
        assert_eq!(plain, with, "attributes 0x{attributes:x}");
    }
}

/// With no policy selected, the encoding is the encoding of the layer for each other target.
/// @relation(SPH-ARCH-V8M-019, scope=function, role=Verifies)
#[test]
fn not_cached_is_the_default() {
    assert_eq!(
        encode_region(&CODE),
        encode_region_with(&CODE, CachePolicy::NotCached)
    );
}

/// The read-back compares the registers with the encoding of the policy that the layer programs.
/// @relation(SPH-ARCH-V8M-019, SPH-SHIM-059, scope=function, role=Verifies)
#[test]
fn the_read_back_holds_the_encoding_of_its_policy() {
    let through = encode_region_with(&CODE, CachePolicy::WriteThrough).expect("the region encodes");
    assert!(holds_region_with(
        Some(&CODE),
        CachePolicy::WriteThrough,
        through
    ));
    assert!(!holds_region_with(
        Some(&CODE),
        CachePolicy::NotCached,
        through
    ));
}
