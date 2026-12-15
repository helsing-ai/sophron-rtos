// @relation(SPH-PORT-026, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The comparison of peripheral names in a constant, for the lookup of the peripherals of the tasks
//! in each chip layer (SPH-PORT-026).

/// Tells whether two names hold the same bytes. The build evaluates it in a constant, where `==` on
/// `str` is not available.
pub const fn same_name(first: &str, second: &str) -> bool {
    let mut first = first.as_bytes();
    let mut second = second.as_bytes();
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one byte of `first`.
    while let Some((byte, rest)) = first.split_first() {
        let Some((other, other_rest)) = second.split_first() else {
            return false;
        };
        if *byte != *other {
            return false;
        }
        first = rest;
        second = other_rest;
    }
    second.is_empty()
}

#[cfg(test)]
mod tests;
