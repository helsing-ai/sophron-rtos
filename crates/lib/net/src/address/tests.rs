// @relation(SPH-LIB-NET-003, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::expect_used,
    clippy::arithmetic_side_effects,
    reason = "test code panics to report a failure"
)]
use super::*;
use std::collections::BTreeSet;

fn id(words: [u32; 4], bits: u8) -> DeviceId {
    DeviceId::new(words, bits).expect("a valid ID")
}

/// @relation(SPH-LIB-NET-003, scope=function, role=Verifies)
#[test]
fn each_address_is_locally_administered_and_unicast() {
    for low in 1..200u32 {
        let mac = mac_address(&id([low, 0x3456_7801, 0x4142_4344, 0], 96));
        assert_eq!(mac[0] & 0b11, 0b10, "{mac:02x?}");
    }
}

/// @relation(SPH-LIB-NET-003, scope=function, role=Verifies)
#[test]
fn the_same_id_gives_the_same_address() {
    let first = mac_address(&id([0x0012_0034, 0x3456_7801, 0x4142_4344, 0], 96));
    let second = mac_address(&id([0x0012_0034, 0x3456_7801, 0x4142_4344, 0], 96));
    assert_eq!(first, second);
}

/// @relation(SPH-LIB-NET-003, scope=function, role=Verifies)
#[test]
fn ids_that_differ_in_one_bit_give_addresses_that_differ() {
    let base = [0x0012_0034, 0x3456_7801, 0x4142_4344, 0];
    let mut addresses = BTreeSet::new();
    addresses.insert(mac_address(&id(base, 96)));
    for bit in 0..96 {
        let mut words = base;
        words[bit / 32] ^= 1 << (bit % 32);
        assert!(addresses.insert(mac_address(&id(words, 96))), "bit {bit}");
    }
}

/// @relation(SPH-LIB-NET-003, scope=function, role=Verifies)
#[test]
fn the_length_of_the_id_is_part_of_the_address() {
    let words = [0x0000_00F0, 0, 0, 0];
    assert_ne!(mac_address(&id(words, 8)), mac_address(&id(words, 16)));
}
