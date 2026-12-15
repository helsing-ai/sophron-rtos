// @relation(SPH-CHIP-U5-011, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

/// The cache is disabled and set to 2-way, invalidated, then enabled in the 2-way mode (RM0456,
/// section 8.7.1: EN bit 0, CACHEINV bit 1, WAYSEL bit 2).
/// @relation(SPH-CHIP-U5-011, scope=function, role=Verifies)
#[test]
fn the_cache_is_invalidated_then_enabled_in_2_way_mode() {
    assert_eq!((CR_EN, CR_CACHEINV, CR_WAYSEL), (1, 1 << 1, 1 << 2));
    assert_eq!(
        CR_DISABLED & CR_EN,
        0,
        "WAYSEL is written with the cache disabled"
    );
    assert_eq!(CR_DISABLED & CR_WAYSEL, CR_WAYSEL);
    assert_eq!(CR_INVALIDATE, CR_WAYSEL | CR_CACHEINV);
    assert_eq!(CR_INVALIDATE & CR_EN, 0);
    assert_eq!(CR_ENABLED, CR_WAYSEL | CR_EN);
    assert_eq!(CR_ENABLED & CR_CACHEINV, 0);
    assert_eq!(SR_BUSYF, 1);
}
