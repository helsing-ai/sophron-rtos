// @relation(SPH-PORT-085, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Proof harnesses of the parts of the two passes (HA-PANIC-EVIDENCE).

use super::{RamPass, parts_of};

/// Tells whether `address` is in the part `[start, end)`.
fn in_part(part: (u32, u32), address: u32) -> bool {
    address >= part.0 && address < part.1
}

/// For every RAM, window and address, the parts do not panic, each part is inside the RAM, and the
/// address is in exactly one part of the two passes when it is in the RAM: in a part of the first
/// pass when it is outside the window, and in a part of the second pass when it is inside.
/// @relation(SPH-PORT-085, scope=function, role=Verifies)
#[kani::proof]
fn the_two_passes_cover_each_address_once() {
    let start: u32 = kani::any();
    let end: u32 = kani::any();
    let window_start: u32 = kani::any();
    let window_end: u32 = kani::any();
    kani::assume(start <= end && window_start <= window_end);
    let first = parts_of(start, end, window_start, window_end, RamPass::OutsideWindow);
    let second = parts_of(start, end, window_start, window_end, RamPass::Window);
    let address: u32 = kani::any();
    let in_ram = address >= start && address < end;
    let in_window = address >= window_start && address < window_end;
    let hits = [first[0], first[1], second[0], second[1]];
    let mut count = 0_u8;
    for part in hits {
        assert!(part.0 <= part.1);
        if in_part(part, address) {
            assert!(in_ram);
            count = count.saturating_add(1);
        }
    }
    if in_ram {
        assert_eq!(count, 1);
        let in_second = in_part(second[0], address) || in_part(second[1], address);
        assert_eq!(in_second, in_window);
    }
}
