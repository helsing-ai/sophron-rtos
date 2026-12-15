// @relation(SPH-CHIP-S32K3-029, SPH-PORT-101, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Proof harnesses of the write plan of the CRC module (HA-PANIC-EVIDENCE).

use super::{FLASH_END, FLASH_START, in_flash, unit_writes};

/// For each range of the program flash, the writes cover each byte of the range once, the byte
/// writes are fewer than four at each end, and the first word write reads an aligned word
/// (SPH-CHIP-S32K3-029).
/// @relation(SPH-CHIP-S32K3-029, SPH-PORT-101, scope=function, role=Verifies)
#[kani::proof]
fn the_s32k3_crc_writes_cover_each_byte_of_a_flash_range_once() {
    let start: u32 = kani::any();
    let length: u32 = kani::any();
    kani::assume(in_flash(start, length));
    let writes = unit_writes(start, length);
    assert!(writes.head < 4 && writes.tail < 4);
    let covered = u64::from(writes.head) + 4 * u64::from(writes.words) + u64::from(writes.tail);
    assert_eq!(covered, u64::from(length));
    if writes.words > 0 {
        assert_eq!((start + writes.head) & 3, 0);
    }
    assert!(start >= FLASH_START && u64::from(start) + u64::from(length) <= u64::from(FLASH_END));
}
