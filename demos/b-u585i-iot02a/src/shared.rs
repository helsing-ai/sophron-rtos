// @relation(DEMO-U5-IOT-007, DEMO-U5-IOT-009, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! A handle to an I2C bus that the sensor task shares between the drivers of the parts on the bus
//! (DEMO-U5-IOT-007). The task uses the bus from one place at a time, so a handle never finds the bus
//! held; when it does, the handle gives an error and no bus activity.

use core::cell::RefCell;
use embedded_hal::i2c::{ErrorKind, ErrorType, I2c, Operation};

/// The error of a shared handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SharedError<E> {
    /// The bus gave this error.
    Bus(E),
    /// Another handle held the bus.
    Contended,
}

impl<E: embedded_hal::i2c::Error> embedded_hal::i2c::Error for SharedError<E> {
    fn kind(&self) -> ErrorKind {
        if let SharedError::Bus(error) = self {
            return error.kind();
        }
        ErrorKind::Other
    }
}

/// A handle to a bus that several drivers share.
pub struct SharedI2c<'bus, I2C: I2c> {
    bus: &'bus RefCell<I2C>,
}

impl<'bus, I2C: I2c> SharedI2c<'bus, I2C> {
    /// A handle to `bus`.
    pub fn new(bus: &'bus RefCell<I2C>) -> SharedI2c<'bus, I2C> {
        SharedI2c { bus }
    }
}

impl<I2C: I2c> ErrorType for SharedI2c<'_, I2C> {
    type Error = SharedError<I2C::Error>;
}

impl<I2C: I2c> I2c for SharedI2c<'_, I2C> {
    fn transaction(
        &mut self,
        address: u8,
        operations: &mut [Operation<'_>],
    ) -> Result<(), SharedError<I2C::Error>> {
        let Ok(mut bus) = self.bus.try_borrow_mut() else {
            return Err(SharedError::Contended);
        };
        bus.transaction(address, operations)
            .map_err(SharedError::Bus)
    }
}

#[cfg(test)]
mod tests;
