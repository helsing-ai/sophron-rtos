// @relation(SPH-LIB-DEV-063, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Bus models for the host tests that record each write of a driver (SPH-LIB-DEV-063).
//!
//! A recording bus wraps a mock bus of `embedded-hal-mock`. The mock checks the transcript, and
//! the wrapper keeps the bytes of each write. A test then checks each register that the driver
//! wrote against the list of writable registers of the data sheet, and each bit that the data
//! sheet fixes against its value.

use embedded_hal::i2c::{self, I2c};
use embedded_hal::spi::{self, Operation, SpiDevice};

/// One register that the data sheet documents as writable, with the bits that it fixes.
#[derive(Clone, Copy, Debug)]
pub struct Writable {
    /// The register address.
    pub register: u8,
    /// The bits of the register that the data sheet fixes, such as reserved bits.
    pub fixed_mask: u8,
    /// The value that the data sheet gives to the fixed bits.
    pub fixed_value: u8,
}

impl Writable {
    /// A register with no fixed bit.
    pub const fn free(register: u8) -> Self {
        Self {
            register,
            fixed_mask: 0,
            fixed_value: 0,
        }
    }

    /// A register whose bits in `fixed_mask` must hold `fixed_value`.
    pub const fn fixed(register: u8, fixed_mask: u8, fixed_value: u8) -> Self {
        Self {
            register,
            fixed_mask,
            fixed_value,
        }
    }
}

/// Check each (register, value) write against the writable registers of the data sheet. The check
/// panics with the register and the value of the first write that the list does not permit.
pub fn check_register_writes(writes: &[(u8, u8)], writable: &[Writable]) {
    assert!(!writes.is_empty(), "the driver wrote no register");
    for (register, value) in writes {
        let entry = writable.iter().find(|w| w.register == *register);
        let Some(entry) = entry else {
            panic!("write of 0x{value:02X} to register 0x{register:02X}, which is not writable");
        };
        assert_eq!(
            value & entry.fixed_mask,
            entry.fixed_value,
            "write of 0x{value:02X} to register 0x{register:02X} changes a fixed bit"
        );
    }
}

/// An I2C bus that records the bytes of each write and delegates each access to `inner`.
///
/// The write of a register pointer before a read, in `write_read`, is not a register write, so
/// the model does not record it.
pub struct RecordingI2c<B> {
    /// The wrapped bus.
    pub inner: B,
    /// The bytes of each write, in bus order.
    pub writes: Vec<Vec<u8>>,
}

impl<B> RecordingI2c<B> {
    /// Wrap a bus.
    pub fn new(inner: B) -> Self {
        Self {
            inner,
            writes: Vec::new(),
        }
    }

    /// Give each write of one register byte and one value byte as (register, value). A longer
    /// write gives one pair for each value byte, at the next register address, as a part with an
    /// address increment takes it.
    pub fn register_writes(&self) -> Vec<(u8, u8)> {
        let mut pairs = Vec::new();
        for bytes in &self.writes {
            let (register, values) = bytes.split_first().expect("a write holds a register");
            for (offset, value) in (0u8..).zip(values.iter()) {
                pairs.push((register.wrapping_add(offset), *value));
            }
        }
        pairs
    }
}

impl<B: i2c::ErrorType> i2c::ErrorType for RecordingI2c<B> {
    type Error = B::Error;
}

impl<B: I2c> I2c for RecordingI2c<B> {
    fn read(&mut self, address: u8, read: &mut [u8]) -> Result<(), Self::Error> {
        self.inner.read(address, read)
    }

    fn write(&mut self, address: u8, write: &[u8]) -> Result<(), Self::Error> {
        self.writes.push(write.to_vec());
        self.inner.write(address, write)
    }

    fn write_read(
        &mut self,
        address: u8,
        write: &[u8],
        read: &mut [u8],
    ) -> Result<(), Self::Error> {
        self.inner.write_read(address, write, read)
    }

    fn transaction(
        &mut self,
        address: u8,
        operations: &mut [i2c::Operation<'_>],
    ) -> Result<(), Self::Error> {
        for operation in operations.iter() {
            if let i2c::Operation::Write(bytes) = operation {
                self.writes.push(bytes.to_vec());
            }
        }
        self.inner.transaction(address, operations)
    }
}

/// An SPI device that records the bytes of each write operation and delegates each transaction to
/// `inner`. The test tells a register write from the address byte of a read.
pub struct RecordingSpi<S> {
    /// The wrapped device.
    pub inner: S,
    /// The bytes of each write operation, in bus order.
    pub writes: Vec<Vec<u8>>,
}

impl<S> RecordingSpi<S> {
    /// Wrap a device.
    pub fn new(inner: S) -> Self {
        Self {
            inner,
            writes: Vec::new(),
        }
    }

    /// Give each write of a register byte with `read_bit` clear and one value byte as (register,
    /// value). A write with `read_bit` set is the address of a read and is not a register write.
    pub fn register_writes(&self, read_bit: u8) -> Vec<(u8, u8)> {
        let mut pairs = Vec::new();
        for bytes in &self.writes {
            let (first, values) = bytes.split_first().expect("a write holds a register");
            if first & read_bit != 0 {
                continue;
            }
            for (offset, value) in (0u8..).zip(values.iter()) {
                pairs.push((first.wrapping_add(offset), *value));
            }
        }
        pairs
    }
}

impl<S: spi::ErrorType> spi::ErrorType for RecordingSpi<S> {
    type Error = S::Error;
}

impl<S: SpiDevice> SpiDevice for RecordingSpi<S> {
    fn transaction(&mut self, operations: &mut [Operation<'_, u8>]) -> Result<(), Self::Error> {
        for operation in operations.iter() {
            if let Operation::Write(bytes) = operation {
                self.writes.push(bytes.to_vec());
            }
        }
        self.inner.transaction(operations)
    }
}
