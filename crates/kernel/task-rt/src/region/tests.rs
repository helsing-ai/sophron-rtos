// @relation(SPH-PORT-041, SPH-PORT-042, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::indexing_slicing,
    clippy::as_conversions,
    reason = "test code takes the address of a local buffer"
)]
use super::*;

/// A region over a buffer of the test, in place of the registers of a peripheral.
fn over(buffer: &mut [u32; 4]) -> Region {
    let base = u32::try_from(buffer.as_mut_ptr() as usize).unwrap_or(0);
    let mut region = Region::from_start_code(base, 16);
    region.base = buffer.as_mut_ptr() as usize;
    region
}

/// @relation(SPH-PORT-042, scope=function, role=Verifies)
#[test]
fn a_word_and_a_byte_reach_their_register() {
    let mut buffer = [0u32; 4];
    let mut region = over(&mut buffer);
    region.write(4, 0x1234_5678);
    region.write_byte(8, 0xAB);
    assert_eq!(region.read(4), 0x1234_5678);
    assert_eq!(region.read_byte(8), 0xAB);
    assert_eq!(buffer[1], 0x1234_5678);
    assert_eq!(
        buffer[2] & 0xFF,
        0xAB,
        "little-endian byte at the register offset"
    );
}

/// @relation(SPH-PORT-041, scope=function, role=Verifies)
#[test]
fn an_access_outside_the_region_or_misaligned_does_nothing() {
    let mut buffer = [7u32; 4];
    let mut region = over(&mut buffer);
    region.write(16, 1);
    region.write(2, 1);
    region.write_byte(16, 1);
    assert_eq!(region.read(16), 0);
    assert_eq!(region.read(2), 0);
    assert_eq!(region.read_byte(u32::MAX), 0);
    assert_eq!(buffer, [7; 4]);
}
