// @relation(DEMO-U5-IOT-007, SPH-LIB-DEV-062, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! What the sensor task does with the result of a read of a part (DEMO-U5-IOT-007): a sample goes to
//! the readings, a read with no new sample changes nothing, a saturated sample adds to the count of
//! saturations and is not a failure (SPH-LIB-DEV-062), and each other error is the failure of the
//! part that the task reports in its health word.

use crate::health::Failure;

/// The kind of an error of a driver, as the sensor task treats it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// A count at a limit of its format.
    Saturated,
    /// A sample outside the range of the part.
    OutOfRange,
    /// The bus failed.
    Bus,
    /// Any other error of a read.
    Other,
}

/// What the task does with one read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome<T> {
    /// A new sample.
    Sample(T),
    /// The part had no new sample.
    Empty,
    /// A saturated sample.
    Saturated,
    /// A failure of the part.
    Failed(Failure),
}

/// Gives the outcome of a read. `kind_of` gives the kind of an error of the driver.
pub fn outcome_of<T, E>(result: Result<Option<T>, E>, kind_of: fn(&E) -> ErrorKind) -> Outcome<T> {
    let read = match result {
        Ok(read) => read,
        Err(error) => return failure_of(kind_of(&error)),
    };
    let Some(sample) = read else {
        return Outcome::Empty;
    };
    Outcome::Sample(sample)
}

/// Gives the outcome of an error of the kind `kind`.
fn failure_of<T>(kind: ErrorKind) -> Outcome<T> {
    if kind == ErrorKind::Saturated {
        return Outcome::Saturated;
    }
    if kind == ErrorKind::OutOfRange {
        return Outcome::Failed(Failure::OutOfRange);
    }
    if kind == ErrorKind::Bus {
        return Outcome::Failed(Failure::Bus);
    }
    Outcome::Failed(Failure::Health)
}

#[cfg(test)]
mod tests;
