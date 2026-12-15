// @relation(SPH-SHIM-063, SPH-SHIM-064, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The decisions of the shim core for the fault interrupts of the chip layer (SPH-SHIM-063,
//! SPH-SHIM-064): whether an interrupt is a fault interrupt, and whether the image table and the
//! alarm leave each fault interrupt to the chip layer.

use crate::sources::Record;

/// Tells whether `irq` is one of the fault interrupts `faults` of the chip layer (SPH-SHIM-064).
pub const fn is_fault_irq(faults: &[u8], irq: u8) -> bool {
    let mut rest = faults;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one interrupt of the list.
    while let Some((fault, tail)) = rest.split_first() {
        if *fault == irq {
            return true;
        }
        rest = tail;
    }
    false
}

/// Tells whether no interrupt record and not the alarm names a fault interrupt (SPH-SHIM-063). A
/// record names its interrupt, and a source record also the line of its source, which the shim core
/// enables for it.
pub const fn faults_are_free(faults: &[u8], alarm: u8, records: &[Record]) -> bool {
    if is_fault_irq(faults, alarm) {
        return false;
    }
    let mut rest = records;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one record of the list.
    while let Some((record, tail)) = rest.split_first() {
        if is_fault_irq(faults, record.irq) {
            return false;
        }
        if let Some((line, _)) = record.source {
            if is_fault_irq(faults, line) {
                return false;
            }
        }
        rest = tail;
    }
    true
}

#[cfg(kani)]
mod proofs;
#[cfg(test)]
mod tests;
