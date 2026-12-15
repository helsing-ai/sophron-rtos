// @relation(SPH-PORT-096, SPH-PORT-098, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::{Register, RegisterAreas, RegisterArray, is_inside};
use core::marker::PhantomData;
use core::ops::Range;

struct Chip;

// SAFETY: the tests construct each register of this chip, and access none of them.
#[allow(unsafe_code)]
unsafe impl RegisterAreas for Chip {
    const AREAS: &'static [Range<usize>] = &[0x4000_0000..0x4000_1000, 0x5800_0000..0x5800_0400];
}

/// @relation(SPH-PORT-096, scope=function, role=Verifies)
#[test]
fn a_register_holds_its_base_plus_its_offset() {
    const CONTROL: Register<u32> = Register::new::<Chip, 0x4000_0000, 0x10>();
    const STATUS: Register<u16> = Register::new::<Chip, 0x5800_0000, 0x3FE>();
    const DATA: Register<u8> = Register::new::<Chip, 0x5800_0000, 0x3FF>();
    assert_eq!(CONTROL.address(), 0x4000_0010);
    assert_eq!(STATUS.address(), 0x5800_03FE);
    assert_eq!(DATA.address(), 0x5800_03FF);
}

/// @relation(SPH-PORT-096, scope=function, role=Verifies)
#[test]
fn an_access_is_inside_only_when_each_of_its_bytes_is_inside_one_area() {
    let areas = [0x1000..0x2000, 0x2000..0x2100];
    assert!(is_inside(&areas, 0x1000, 4), "the first word of an area");
    assert!(is_inside(&areas, 0x1FFC, 4), "the last word of an area");
    assert!(
        !is_inside(&areas, 0x0FFC, 4),
        "the word before the first area"
    );
    assert!(
        !is_inside(&areas, 0x1FFE, 4),
        "a word over the end of an area, into the next area, is in neither"
    );
    assert!(
        !is_inside(&areas, 0x20FE, 4),
        "a word over the end of the last area"
    );
    assert!(
        is_inside(&areas, 0x20FF, 1),
        "the last byte of the second area"
    );
    assert!(
        !is_inside(&areas, 0x2100, 1),
        "the byte after the last area"
    );
    assert!(!is_inside(&areas, usize::MAX, 1), "an end that overflows");
    assert!(!is_inside(&[], 0x1000, 4), "no area");
}

/// @relation(SPH-PORT-096, scope=function, role=Verifies)
#[test]
fn an_array_gives_each_register_at_its_stride_and_no_register_past_its_count() {
    const PORTS: RegisterArray<u32> = RegisterArray::new::<Chip, 0x4000_0000, 0x18, 0x400, 4>();
    const ONE: RegisterArray<u8> = RegisterArray::new::<Chip, 0x5800_0000, 0x3FF, 1, 1>();
    let addresses: Vec<Option<usize>> = (0..5)
        .map(|index| PORTS.get(index).map(|register| register.address))
        .collect();
    assert_eq!(
        addresses,
        [
            Some(0x4000_0018),
            Some(0x4000_0418),
            Some(0x4000_0818),
            Some(0x4000_0C18),
            None
        ]
    );
    assert_eq!(
        ONE.get(0).map(|register| register.address),
        Some(0x5800_03FF)
    );
    assert_eq!(ONE.get(1), None, "the first index past the count");
    assert_eq!(PORTS.get(usize::MAX), None, "the largest index");
}

/// A register at the address of a word of host memory, for the access tests. The address is outside
/// each area of `Chip`, so only a test constructs it.
fn register_at(word: &mut u32) -> Register<u32> {
    let address = core::ptr::from_mut(word).expose_provenance();
    Register {
        address,
        width: PhantomData,
    }
}

/// @relation(SPH-PORT-098, scope=function, role=Verifies)
#[test]
fn a_write_then_a_read_gives_the_value_written() {
    let mut word = 0_u32;
    let register = register_at(&mut word);
    register.write(0xA5A5_0F0F);
    assert_eq!(register.read(), 0xA5A5_0F0F);
    register.write(0);
    assert_eq!(register.read(), 0);
    assert_eq!(word, 0);
}

/// @relation(SPH-PORT-098, scope=function, role=Verifies)
#[test]
fn a_modify_clears_then_sets_and_keeps_each_other_bit() {
    let mut word = 0xFFFF_0000_u32;
    let register = register_at(&mut word);
    register.modify(0x0F00_0000, 0x0000_00F0);
    assert_eq!(register.read(), 0xF0FF_00F0);
    register.modify(0x0000_00F0, 0x0000_00F0);
    assert_eq!(register.read(), 0xF0FF_00F0, "a bit in both masks ends set");
    register.modify(0, 0);
    assert_eq!(register.read(), 0xF0FF_00F0, "empty masks change nothing");
}

/// @relation(SPH-PORT-098, scope=function, role=Verifies)
#[test]
fn a_narrow_write_changes_only_its_own_bytes() {
    let mut word = 0x1122_3344_u32;
    let base = core::ptr::from_mut(&mut word).expose_provenance();
    let half: Register<u16> = Register {
        address: base,
        width: PhantomData,
    };
    let byte: Register<u8> = Register {
        address: base + 3,
        width: PhantomData,
    };
    half.write(0xBEEF);
    byte.write(0xAA);
    let expected = u32::from_ne_bytes({
        let mut bytes = 0x1122_3344_u32.to_ne_bytes();
        bytes[..2].copy_from_slice(&0xBEEF_u16.to_ne_bytes());
        bytes[3] = 0xAA;
        bytes
    });
    assert_eq!(word, expected);
}
