// @relation(DEMO-U5-IOT-007, SPH-SUP-031, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The health word of the sensor task (DEMO-U5-IOT-007). Zero is a pass. Each other value names the
//! first part that failed in its high byte and the kind of the failure in its low byte, so the code
//! is an enumeration and holds no data that the task received (SPH-SUP-031).

/// The health word of a pass.
pub const PASS: u16 = 0;

/// A part of the sensor bus, in the order of the health word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The ISM330DHCX.
    Imu = 1,
    /// The IIS2MDC.
    Magnetometer = 2,
    /// The LPS22HH.
    Barometer = 3,
    /// The HTS221.
    Hygrometer = 4,
}

/// The kind of a failure of a part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// `configure` failed: a wrong identity, a reset that did not end, or a register that did not
    /// read back.
    Configuration = 1,
    /// The self-test of the part failed.
    SelfTest = 2,
    /// `health` found a part that lost its configuration.
    Health = 3,
    /// The bus failed.
    Bus = 4,
    /// A sample is outside the range of the part.
    OutOfRange = 5,
}

/// Gives the health word of a failure of a part.
pub const fn word_of(part: Part, failure: Failure) -> u16 {
    u16::from_be_bytes([part as u8, failure as u8])
}

/// The first failure of a period, which the task reports at the end of the period.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Report {
    word: u16,
}

impl Report {
    /// Records a failure, unless the period holds an earlier one.
    pub fn record(&mut self, part: Part, failure: Failure) {
        if self.word == PASS {
            self.word = word_of(part, failure);
        }
    }

    /// Gives the health word of the period and starts the next period.
    pub fn take(&mut self) -> u16 {
        let word = self.word;
        self.word = PASS;
        word
    }
}

#[cfg(test)]
mod tests;
