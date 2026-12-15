// @relation(SPH-LIB-DEV-056, SPH-LIB-DEV-057, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// Bounded model-checking proofs (Kani): an address is one byte, so a proof ranges over every value.
use super::*;

/// A set holds an address after its insert exactly when the address is a 7-bit address, and the
/// insert of a value above 0x7F changes nothing.
/// @relation(SPH-LIB-DEV-056, scope=function, role=Verifies)
#[kani::proof]
fn i2c_scan_insert_holds_only_seven_bit_addresses() {
    let address: u8 = kani::any();
    let mut set = Addresses::EMPTY;
    set.insert(address);
    assert_eq!(set.contains(address), address <= 0x7F);
    if address > 0x7F {
        assert_eq!(set, Addresses::EMPTY);
    }
}

/// The comparison of one found address with one declared address: the address is missing exactly
/// when it is declared and not found, unexpected exactly when it is found and not declared, and the
/// two agree exactly when both are the same 7-bit address.
/// @relation(SPH-LIB-DEV-057, scope=function, role=Verifies)
#[kani::proof]
fn i2c_scan_compare_of_one_address() {
    let found_address: u8 = kani::any();
    let declared: u8 = kani::any();
    let mut found = Addresses::EMPTY;
    found.insert(found_address);
    let differences = compare(&found, &[declared]);
    let probe: u8 = kani::any();
    let is_declared = probe == declared && probe <= 0x7F;
    let is_found = probe == found_address && probe <= 0x7F;
    assert_eq!(
        differences.missing.contains(probe),
        is_declared && !is_found
    );
    assert_eq!(
        differences.unexpected.contains(probe),
        is_found && !is_declared
    );
    assert_eq!(differences.invalid_declared, declared > 0x7F);
}
