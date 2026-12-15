// @relation(SPH-ARCH-V7M-014, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::expect_used,
    reason = "test code panics to report a failure"
)]
use super::*;

/// The CCSIDR of the Cortex-M7 data cache of 16 KiB: 128 sets, 4 ways, lines of 32 bytes.
const CCSIDR_16K: u32 = (127 << 13) | (3 << 3) | 1;
/// The CLIDR of the Cortex-M7 with both level 1 caches.
const CLIDR_M7: u32 = 0x0900_0003;
/// The CLIDR of a processor with no cache, such as the Cortex-M4.
const CLIDR_NONE: u32 = 0;

/// @relation(SPH-ARCH-V7M-014, scope=function, role=Verifies)
#[test]
fn every_line_of_the_data_cache_is_invalidated_one_time() {
    let geometry = CacheGeometry::from_ccsidr(CCSIDR_16K);
    let mut words = Vec::new();
    for way in 0..=geometry.last_way {
        for set in 0..=geometry.last_set {
            words.push(geometry.set_way_word(set, way));
        }
    }
    assert_eq!(words.len(), 128 * 4);
    let mut sorted = words.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), words.len(), "a set and way is repeated");
    assert_eq!(words[0], 0);
    assert_eq!(*words.last().expect("words"), (3 << 30) | (127 << 5));
}

/// @relation(SPH-ARCH-V7M-014, scope=function, role=Verifies)
#[test]
fn a_cache_of_one_way_has_no_way_bits() {
    let geometry = CacheGeometry::from_ccsidr((63 << 13) | 1);
    assert_eq!(geometry.set_way_word(63, 0), 63 << 5);
}

/// @relation(SPH-ARCH-V7M-014, scope=function, role=Verifies)
#[test]
fn only_a_disabled_cache_that_exists_is_enabled() {
    let both = caches_to_enable(CLIDR_M7, 0);
    assert!(
        both.instruction && both.data,
        "both caches of a reset Cortex-M7"
    );
    let enabled = caches_to_enable(CLIDR_M7, CCR_IC | CCR_DC);
    assert!(
        !enabled.instruction && !enabled.data,
        "an enabled cache stays as it is"
    );
    let data_only = caches_to_enable(CLIDR_M7, CCR_IC);
    assert!(!data_only.instruction && data_only.data);
    let none = caches_to_enable(CLIDR_NONE, 0);
    assert!(!none.instruction && !none.data, "a processor with no cache");
}

/// @relation(SPH-ARCH-V7M-014, scope=function, role=Verifies)
#[test]
fn each_kind_of_level_1_cache_enables_only_the_caches_that_exist() {
    let instruction_only = caches_to_enable(1, 0);
    assert!(
        instruction_only.instruction && !instruction_only.data,
        "Ctype1 1: an instruction cache only"
    );
    let data_only = caches_to_enable(2, 0);
    assert!(
        !data_only.instruction && data_only.data,
        "Ctype1 2: a data cache only"
    );
    let unified = caches_to_enable(4, 0);
    assert!(
        !unified.instruction && unified.data,
        "Ctype1 4: one unified cache is a data cache"
    );
    for reserved in [5, 6, 7] {
        let none = caches_to_enable(reserved, 0);
        assert!(
            !none.instruction && !none.data,
            "Ctype1 {reserved} is reserved"
        );
    }
}
