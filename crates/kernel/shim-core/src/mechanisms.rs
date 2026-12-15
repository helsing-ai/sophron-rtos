// @relation(SPH-PORT-112, SPH-PORT-115, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The hardware safety mechanisms of a chip: each mechanism that the chip layer enables, the faults
//! that it detects, the reaction of the chip layer, its start-up test and the time to the safe state
//! (SPH-PORT-112, SPH-PORT-115). The chip layer states the list as a constant of its
//! [`crate::Chip`] implementation, so that the integrator can take the diagnostic coverage of the
//! part from it (SPH-AC-046).

/// The start-up test of a hardware safety mechanism (SPH-PORT-113).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MechanismTest {
    /// Before the first task runs, the chip layer injects a fault into the mechanism and confirms
    /// its report. The text names the means of injection.
    StartUp(&'static str),
    /// The chip gives no means to inject a fault into the mechanism. The text gives the reason, so
    /// that the safety analysis of the system treats the mechanism as untested.
    None(&'static str),
}

/// One hardware safety mechanism that a chip layer enables (SPH-PORT-112).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mechanism {
    /// The name of the mechanism, as the reference manual of the chip gives it.
    pub name: &'static str,
    /// The faults that the mechanism detects.
    pub faults: &'static str,
    /// The reaction of the chip layer to a report of the mechanism.
    pub reaction: &'static str,
    /// The start-up test of the mechanism, or the reason that it has none.
    pub test: MechanismTest,
    /// The longest time from the start of the fault interrupt of the mechanism to the start of the
    /// safe-state operation of the chip layer, which puts the controlled pins in their inactive state
    /// first, in microseconds (SPH-PORT-115). The integrator adds the longest kernel entry of the
    /// system, because the fault interrupt waits for it (SPH-AC-083).
    pub fault_path_us: u32,
    /// The longest time from a report of the mechanism to the fault signal on a pin of the chip, in
    /// microseconds, or `None` when the chip signals no fault on a pin (SPH-PORT-115).
    pub pin_signal_us: Option<u32>,
}

impl Mechanism {
    /// Tells whether the mechanism states each fact of SPH-PORT-112 and SPH-PORT-115: a name, its
    /// faults, its reaction and the text of its test that are not empty, a fault path time that is
    /// not zero, and a pin signal time that is not zero when the chip has a fault pin.
    pub const fn is_complete(&self) -> bool {
        let named = !self.name.is_empty() && !self.faults.is_empty() && !self.reaction.is_empty();
        let tested = !test_text(self.test).is_empty();
        let pin = pin_time_stated(self.pin_signal_us);
        named && tested && pin && self.fault_path_us > 0
    }
}

/// Gives the text of a test: the means of injection, or the reason that the mechanism has no test.
const fn test_text(test: MechanismTest) -> &'static str {
    if let MechanismTest::StartUp(means) = test {
        return means;
    }
    let MechanismTest::None(reason) = test else {
        return "";
    };
    reason
}

/// Tells whether a pin signal time is stated: not zero, or `None` for a chip with no fault pin.
const fn pin_time_stated(time: Option<u32>) -> bool {
    let Some(us) = time else {
        return true;
    };
    us > 0
}

/// Tells whether each mechanism of a list is complete (SPH-PORT-112). A chip layer that enables no
/// hardware safety mechanism states an empty list, which is complete.
pub const fn mechanisms_are_complete(mechanisms: &[Mechanism]) -> bool {
    let mut rest = mechanisms;
    // HA-ALLOW(HA-BOUNDED-LOOP): no `for` loop in a `const fn`; each pass takes one mechanism.
    while let Some((mechanism, tail)) = rest.split_first() {
        if !mechanism.is_complete() {
            return false;
        }
        rest = tail;
    }
    true
}

#[cfg(test)]
mod tests;
