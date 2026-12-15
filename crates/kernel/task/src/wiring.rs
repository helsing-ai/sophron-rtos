// @relation(SPH-PORT-041, SPH-BLD-015, SPH-BLD-019, SPH-BLD-029, SPH-BLD-030, SPH-BLD-058, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The wiring of the devices on the buses of a task, as the start code gives it (SPH-PORT-041,
//! SPH-BLD-015).
//!
//! A device handle is the one value that names a device: task code cannot create one or copy one,
//! so one driver at a time reaches each device. A pin grant tells a GPIO driver task which client may
//! drive which pin.

use crate::abi::TaskIndex;

/// The handle of a device on an SPI bus that the task owns.
pub struct SpiDeviceHandle {
    select_driver: TaskIndex,
    select_port: u8,
    select_pin: u8,
    mode: u8,
    max_hz: u32,
}

impl SpiDeviceHandle {
    /// Creates the handle. Only the start code calls this, from the board declaration (SPH-BLD-015).
    #[doc(hidden)]
    pub fn from_start_code(
        select_driver: TaskIndex,
        select_port: u8,
        select_pin: u8,
        mode: u8,
        max_hz: u32,
    ) -> SpiDeviceHandle {
        SpiDeviceHandle {
            select_driver,
            select_port,
            select_pin,
            mode,
            max_hz,
        }
    }

    /// The GPIO driver task that drives the chip select.
    pub fn select_driver(&self) -> TaskIndex {
        self.select_driver
    }

    /// The port of the chip select, as the GPIO driver task numbers its ports.
    pub fn select_port(&self) -> u8 {
        self.select_port
    }

    /// The pin of the chip select, 0 to 15.
    pub fn select_pin(&self) -> u8 {
        self.select_pin
    }

    /// The clock mode, 0 to 3.
    pub fn mode(&self) -> u8 {
        self.mode
    }

    /// The highest clock of the device in hertz.
    pub fn max_hz(&self) -> u32 {
        self.max_hz
    }
}

/// The handle of an output pin of the board that the task drives through the GPIO driver task that
/// owns its port (SPH-BLD-058).
pub struct OutputPinHandle {
    driver: TaskIndex,
    port: u8,
    pin: u8,
}

impl OutputPinHandle {
    /// Creates the handle. Only the start code calls this, from the board declaration (SPH-BLD-058).
    #[doc(hidden)]
    pub fn from_start_code(driver: TaskIndex, port: u8, pin: u8) -> OutputPinHandle {
        OutputPinHandle { driver, port, pin }
    }

    /// The GPIO driver task that drives the pin.
    pub fn driver(&self) -> TaskIndex {
        self.driver
    }

    /// The port of the pin, as the GPIO driver task numbers its ports.
    pub fn port(&self) -> u8 {
        self.port
    }

    /// The pin, 0 to 15.
    pub fn pin(&self) -> u8 {
        self.pin
    }
}

/// The handle of a device on an I2C bus that the task owns.
pub struct I2cDeviceHandle {
    address: u8,
}

impl I2cDeviceHandle {
    /// Creates the handle. Only the start code calls this, from the board declaration (SPH-BLD-015).
    #[doc(hidden)]
    pub fn from_start_code(address: u8) -> I2cDeviceHandle {
        I2cDeviceHandle { address }
    }

    /// The 7-bit address.
    pub fn address(&self) -> u8 {
        self.address
    }
}

/// The output type of a pin that a GPIO driver task drives (SPH-PORT-040).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputType {
    /// The pin drives both levels.
    PushPull,
    /// The pin drives the low level only, and an external pull gives the high level.
    OpenDrain,
}

/// An output pin of a GPIO driver task (SPH-BLD-015, SPH-PORT-040).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PinGrant {
    /// The port, as the GPIO driver task numbers the ports that it owns.
    pub port: u8,
    /// The pin, 0 to 15.
    pub pin: u8,
    /// The client task that drives the pin, or none: the pin then keeps its initial level.
    pub client: Option<TaskIndex>,
    /// The level of the pin before the client drives it. A chip select starts high.
    pub initial_high: bool,
    /// The output type.
    pub output: OutputType,
}

/// A DMA buffer of a client of a DMA task, as the start code of the DMA task holds it (SPH-BLD-019).
/// A client names the buffer by its index, never by its address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DmaGrant {
    /// The index of the buffer in the manifest.
    pub index: u8,
    /// The client task that owns the buffer.
    pub client: TaskIndex,
    /// The address of the first byte.
    pub base: u32,
    /// The number of bytes.
    pub size: u32,
}

/// A client of a block driver task, as the start code of the driver holds it (SPH-BLD-029). The
/// client addresses blocks 0 to `blocks - 1`; the driver adds `first_block`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockClient {
    /// The client task.
    pub client: TaskIndex,
    /// The first block of the range of the client on the device.
    pub first_block: u32,
    /// The number of blocks of the range.
    pub blocks: u32,
    /// The priority of the client: a smaller value is a higher priority (SPH-PORT-052).
    pub priority: u8,
}

/// A block buffer that a client shares with its block driver task, as the start code of the driver
/// holds it (SPH-BLD-030). The client names the buffer by its index, never by its address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockBufferGrant {
    /// The index of the buffer in the manifest.
    pub index: u8,
    /// The client task that shares the buffer.
    pub client: TaskIndex,
    /// The number of blocks that the buffer holds.
    pub blocks: u32,
}

/// Memory that a task shares with another task or with a bus master: a shared region that the start
/// code gives (SPH-BLD-018, SPH-BLD-030).
pub trait SharedMemory {
    /// The index of the buffer in the manifest.
    fn index(&self) -> u8;
    /// The bytes of the buffer.
    fn bytes(&mut self) -> &mut [u8];
}
