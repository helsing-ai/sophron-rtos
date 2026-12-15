// @relation(SPH-LIB-DEV-056, SPH-LIB-DEV-057, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;
use embedded_hal::i2c::{ErrorKind, NoAcknowledgeSource};
use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTx};

/// The probe of each address of a scan, with `present` acknowledging and each other address
/// refusing its address.
fn scan_transactions(present: &[u8]) -> Vec<I2cTx> {
    let refused = ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address);
    (FIRST_ADDRESS..=LAST_ADDRESS)
        .map(|address| {
            let probe = if reads_to_probe(address) {
                I2cTx::read(address, vec![0])
            } else {
                I2cTx::write(address, vec![])
            };
            if present.contains(&address) {
                probe
            } else {
                probe.with_error(refused)
            }
        })
        .collect()
}

/// A scan probes each address from 0x08 to 0x77 one time, in order, and gives the addresses that
/// acknowledged.
/// @relation(SPH-LIB-DEV-056, scope=function, role=Verifies)
#[test]
fn a_scan_probes_each_address_once_and_gives_those_that_acknowledged() {
    let present = [0x10, 0x1E, 0x56, 0x5D, 0x5F, 0x6B];
    let mut bus = I2cMock::new(&scan_transactions(&present));
    let found = scan(&mut bus);
    bus.done();
    let listed: Vec<u8> = found.addresses().collect();
    assert_eq!(listed, present);
    for address in 0..=0x7F {
        assert_eq!(found.contains(address), present.contains(&address));
    }
}

/// The reserved addresses of the I2C-bus specification are never probed, and are never in a result.
/// @relation(SPH-LIB-DEV-056, scope=function, role=Verifies)
#[test]
fn a_scan_does_not_probe_the_reserved_addresses() {
    assert_eq!((FIRST_ADDRESS, LAST_ADDRESS), (0x08, 0x77));
    let mut bus = I2cMock::new(&scan_transactions(&[]));
    let found = scan(&mut bus);
    bus.done();
    assert_eq!(found.addresses().count(), 0);
    for reserved in (0x00..0x08).chain(0x78..=0x7F) {
        assert!(!found.contains(reserved), "{reserved:#04x}");
    }
}

/// The probe at 0x30 to 0x37 and 0x50 to 0x5F is a read of one byte, and at each other address a
/// write of zero bytes.
/// @relation(SPH-LIB-DEV-056, scope=function, role=Verifies)
#[test]
fn the_probe_reads_one_byte_only_at_the_eeprom_addresses() {
    for address in FIRST_ADDRESS..=LAST_ADDRESS {
        let eeprom = (0x30..=0x37).contains(&address) || (0x50..=0x5F).contains(&address);
        assert_eq!(reads_to_probe(address), eeprom, "{address:#04x}");
    }
}

/// An error other than a refused address is not an acknowledgement either, and the scan goes on.
/// @relation(SPH-LIB-DEV-056, scope=function, role=Verifies)
#[test]
fn a_bus_error_at_one_address_is_not_an_acknowledgement() {
    let mut expected = scan_transactions(&[0x6B]);
    let index = usize::from(0x1E - FIRST_ADDRESS);
    expected[index] = I2cTx::write(0x1E, vec![]).with_error(ErrorKind::Bus);
    let mut bus = I2cMock::new(&expected);
    let found = scan(&mut bus);
    bus.done();
    assert!(!found.contains(0x1E));
    assert!(found.contains(0x6B));
}

/// The comparison gives each declared address that did not acknowledge, and each address that
/// acknowledged and is not declared.
/// @relation(SPH-LIB-DEV-057, scope=function, role=Verifies)
#[test]
fn the_comparison_gives_the_missing_and_the_unexpected_addresses() {
    let mut found = Addresses::EMPTY;
    for address in [0x10, 0x1E, 0x5D, 0x6B] {
        found.insert(address);
    }
    let differences = compare(&found, &[0x1E, 0x5D, 0x5F, 0x6B]);
    let missing: Vec<u8> = differences.missing.addresses().collect();
    let unexpected: Vec<u8> = differences.unexpected.addresses().collect();
    assert_eq!(missing, [0x5F]);
    assert_eq!(unexpected, [0x10]);
    assert!(!differences.is_empty());
    let same = compare(&found, &[0x10, 0x1E, 0x5D, 0x6B]);
    assert!(same.is_empty());
}

/// A declared address above 0x7F is not a 7-bit address, so the comparison reports it as a
/// difference and lists no address for it.
/// @relation(SPH-LIB-DEV-057, scope=function, role=Verifies)
#[test]
fn a_declared_address_above_0x7f_is_a_difference() {
    let differences = compare(&Addresses::EMPTY, &[0x80]);
    assert_eq!(differences.missing.addresses().count(), 0);
    assert!(differences.invalid_declared);
    assert!(!differences.is_empty());
}
