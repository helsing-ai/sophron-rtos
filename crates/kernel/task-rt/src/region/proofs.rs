// @relation(SPH-PORT-041, SPH-PORT-042, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Proof harnesses of the register address of a peripheral handle (HA-PANIC-EVIDENCE).

use super::{Region, Width};

/// For every base, size, offset and width, a byte or a word: `address` does not panic, and gives an
/// address exactly when the register lies in the region, is aligned to its width, and the address
/// does not wrap. The address is the base plus the offset (SPH-PORT-041, SPH-PORT-042).
/// @relation(SPH-PORT-041, SPH-PORT-042, scope=function, role=Verifies)
#[kani::proof]
fn address_is_inside_the_region_and_aligned() {
    let base: u32 = kani::any();
    let size: u32 = kani::any();
    let offset: u32 = kani::any();
    let width = if kani::any() {
        Width::Byte
    } else {
        Width::Word
    };
    let region = Region::from_start_code(base, size);
    let bytes: u32 = if width == Width::Byte { 1 } else { 4 };
    let end = u64::from(offset) + u64::from(bytes);
    let inside = end <= u64::from(size);
    let aligned = offset % bytes == 0;
    let address = u64::from(base) + u64::from(offset);
    let fits = usize::try_from(address).is_ok();
    match region.address(offset, width) {
        Some(found) => {
            assert!(inside && aligned && fits);
            assert_eq!(u64::try_from(found).ok(), Some(address));
        }
        None => assert!(!(inside && aligned && fits)),
    }
}
