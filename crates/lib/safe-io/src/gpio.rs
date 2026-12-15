// @relation(SPH-PORT-032, SPH-PORT-040, SPH-BLD-033, SPH-PORT-081, SPH-PORT-082, SPH-PORT-083, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Output pins between tasks (SPH-PORT-040), and an SPI device with its chip select on a GPIO driver
//! task (SPH-PORT-081).
//!
//! A GPIO driver task owns one or more GPIO ports, and drives each pin that the system grants to a
//! client: [`GpioServer`]. The grants come from the start code (SPH-BLD-015). A grant
//! with no client is a pin that keeps its initial level, such as the supply enable of a sensor. The client holds no access to the port; [`RemotePin`] gives it the
//! `embedded-hal` [`OutputPin`] trait through requests (SPH-PORT-032), and [`RemoteSpiDevice`]
//! frames each transaction of an SPI bus that the client owns with a chip select of the port.
//!
//! The port is behind the [`Port`] trait, so the host tests give a model, and only the target gives
//! the registers.

use embedded_hal::digital::{self, OutputPin};
use embedded_hal::spi::{self, Operation, SpiBus, SpiDevice};
use hs_sophron_task::{
    Incoming, OutputPinHandle, OutputType, PinGrant, SendOutcome, SpiDeviceHandle, Start, Sys,
    TaskIndex, microseconds_of,
};

/// Drives a pin low. The payload is the port and the pin, one byte each.
pub const OP_SET_LOW: u16 = 48;
/// Drives a pin high. The payload is the port and the pin, one byte each.
pub const OP_SET_HIGH: u16 = 49;

/// The pin has the level of the request.
pub const CODE_DONE: u16 = 0;
/// The driver does not serve the operation code.
pub const CODE_UNKNOWN: u16 = 1;
/// The system does not grant the pin to the sender (SPH-PORT-040).
pub const CODE_NOT_GRANTED: u16 = 2;
/// The payload is not a port of the driver and a pin of that port.
pub const CODE_BAD_REQUEST: u16 = 3;

/// The output stage of a GPIO port or bank.
pub trait Port {
    /// The number of pins of the port: 16 for a port of the STM32H7, 48 for the bank of the
    /// RP2350B (SPH-BLD-033).
    fn pin_count(&self) -> u8;

    /// Makes `pin` an output of type `output` with the level `high`.
    fn configure_output(&mut self, pin: u8, high: bool, output: OutputType);
    /// Drives `pin` to the level `high`.
    fn set(&mut self, pin: u8, high: bool);
}

/// Makes each granted pin an output at its initial level, with its output type.
fn configure_outputs<P: Port>(ports: &mut [P], grants: &[PinGrant]) {
    for grant in grants {
        if let Some(port) = ports.get_mut(usize::from(grant.port)) {
            port.configure_output(grant.pin, grant.initial_high, grant.output);
        }
    }
}

/// The driver side: drives the granted pins of the ports that it owns.
pub struct GpioServer<'grants, P: Port, const PORTS: usize> {
    ports: [P; PORTS],
    grants: &'grants [PinGrant],
}

impl<'grants, P: Port, const PORTS: usize> GpioServer<'grants, P, PORTS> {
    /// Creates a server that owns `ports`, and refuses each pin that `grants` does not give to the
    /// sender. The port of a grant is an index into `ports`. On the first start after boot, it makes
    /// each granted pin an output at its initial level, with its output type. On a restart, it keeps the level of each
    /// pin, which the port kept through the restart (SPH-PORT-040, SPH-SUP-011).
    pub fn new(
        mut ports: [P; PORTS],
        grants: &'grants [PinGrant],
        start: Start,
    ) -> GpioServer<'grants, P, PORTS> {
        if let Start::Boot = start {
            configure_outputs(&mut ports, grants);
        }
        GpioServer { ports, grants }
    }

    /// Gives the ports back.
    pub fn release(self) -> [P; PORTS] {
        self.ports
    }

    /// Tells whether the system grants pin `pin` of port `port` to `client`.
    fn granted(&self, port: u8, pin: u8, client: TaskIndex) -> bool {
        for grant in self.grants {
            let same = grant.port == port && grant.pin == pin;
            if same && grant.client == Some(client) {
                return true;
            }
        }
        false
    }

    /// Decides one request, and drives the pin when the request is valid.
    pub fn decide(&mut self, sender: TaskIndex, op: u16, payload: &[u8]) -> u16 {
        let high = op == OP_SET_HIGH;
        let known = high || op == OP_SET_LOW;
        if !known {
            return CODE_UNKNOWN;
        }
        let [port, pin] = payload else {
            return CODE_BAD_REQUEST;
        };
        let Some(target) = self.ports.get(usize::from(*port)) else {
            return CODE_BAD_REQUEST;
        };
        if *pin >= target.pin_count() {
            return CODE_BAD_REQUEST;
        }
        if !self.granted(*port, *pin, sender) {
            return CODE_NOT_GRANTED;
        }
        if let Some(target) = self.ports.get_mut(usize::from(*port)) {
            target.set(*pin, high);
        }
        CODE_DONE
    }

    /// Serves one request, and replies to it.
    pub fn handle<S: Sys>(&mut self, sys: &S, request: &Incoming) {
        let payload = request.payload.as_slice().unwrap_or(&[]);
        let code = self.decide(request.sender.index, request.op, payload);
        let _ = sys.reply(request.sender, code, &[]);
    }
}

/// The error of a pin request: the driver refused it, or failed before it replied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinError {
    /// The system does not grant the pin to the caller.
    NotGranted,
    /// The driver refused the request as malformed, or replied with a code that is not known.
    BadRequest,
    /// The driver task faulted or restarted before it replied.
    DriverFailed,
}

impl digital::Error for PinError {
    fn kind(&self) -> digital::ErrorKind {
        digital::ErrorKind::Other
    }
}

/// The client side: one output pin through requests to a GPIO driver task.
pub struct RemotePin<'sys, S: Sys> {
    sys: &'sys S,
    driver: TaskIndex,
    port: u8,
    pin: u8,
}

impl<'sys, S: Sys> RemotePin<'sys, S> {
    /// Creates pin `pin` of port `port` of the GPIO driver task `driver`. The manifest shall permit
    /// the caller to send to the driver.
    pub fn new(sys: &'sys S, driver: TaskIndex, port: u8, pin: u8) -> RemotePin<'sys, S> {
        RemotePin {
            sys,
            driver,
            port,
            pin,
        }
    }

    /// Creates the chip select of an SPI device, from the handle that the start code gives the
    /// owner of the bus (SPH-BLD-015).
    pub fn select_of(sys: &'sys S, device: &SpiDeviceHandle) -> RemotePin<'sys, S> {
        RemotePin::new(
            sys,
            device.select_driver(),
            device.select_port(),
            device.select_pin(),
        )
    }

    /// Gives the remote pin of an output pin of the board that the task drives (SPH-BLD-058).
    pub fn output_of(sys: &'sys S, pin: &OutputPinHandle) -> RemotePin<'sys, S> {
        RemotePin::new(sys, pin.driver(), pin.port(), pin.pin())
    }

    /// Gives the task interface.
    pub fn sys(&self) -> &'sys S {
        self.sys
    }

    fn request(&mut self, op: u16) -> Result<(), PinError> {
        let outcome = self
            .sys
            .send(self.driver, op, &[self.port, self.pin], &mut []);
        let SendOutcome::Replied { code, .. } = outcome else {
            return Err(PinError::DriverFailed);
        };
        if code == CODE_DONE {
            return Ok(());
        }
        if code == CODE_NOT_GRANTED {
            return Err(PinError::NotGranted);
        }
        Err(PinError::BadRequest)
    }
}

impl<S: Sys> digital::ErrorType for RemotePin<'_, S> {
    type Error = PinError;
}

impl<S: Sys> OutputPin for RemotePin<'_, S> {
    fn set_low(&mut self) -> Result<(), PinError> {
        self.request(OP_SET_LOW)
    }

    fn set_high(&mut self) -> Result<(), PinError> {
        self.request(OP_SET_HIGH)
    }
}

/// The error of a transaction of a [`RemoteSpiDevice`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceError<B> {
    /// The bus reported an error.
    Bus(B),
    /// The GPIO driver task did not drive the chip select.
    ChipSelect(PinError),
}

impl<B: spi::Error> spi::Error for DeviceError<B> {
    fn kind(&self) -> spi::ErrorKind {
        if let DeviceError::Bus(error) = self {
            return error.kind();
        }
        spi::ErrorKind::ChipSelectFault
    }
}

/// An SPI device on a bus that the caller owns, with its chip select on a pin of a GPIO driver
/// task (SPH-PORT-081). The chip select is active low. It goes low before the operations and high
/// after them, also after a bus error. When it does not go low, no operation reaches the bus
/// (SPH-PORT-082).
pub struct RemoteSpiDevice<'sys, B: SpiBus, S: Sys> {
    bus: B,
    select: RemotePin<'sys, S>,
}

impl<'sys, B: SpiBus, S: Sys> RemoteSpiDevice<'sys, B, S> {
    /// Creates the device from its bus and its chip select.
    pub fn new(bus: B, select: RemotePin<'sys, S>) -> RemoteSpiDevice<'sys, B, S> {
        RemoteSpiDevice { bus, select }
    }

    /// Gives the task interface.
    pub fn sys(&self) -> &'sys S {
        self.select.sys()
    }

    /// Gives the bus and the chip select back.
    pub fn release(self) -> (B, RemotePin<'sys, S>) {
        (self.bus, self.select)
    }

    /// Waits until the bus has sent each earlier byte, then for at least `ns` nanoseconds by the
    /// monotonic clock of the task (SPH-PORT-083). The wait reads the clock until the deadline, so
    /// its time counts against the budget of the task. A delay of a sensor protocol is short; a task
    /// that waits longer uses its timer.
    fn delay(&mut self, ns: u32) -> Result<(), B::Error> {
        let flushed = self.bus.flush();
        if flushed.is_err() {
            return flushed;
        }
        let sys = self.select.sys();
        let deadline = sys.now_us().saturating_add(u64::from(microseconds_of(ns)));
        // HA-ALLOW(HA-BOUNDED-LOOP): the monotonic clock reaches the deadline, and the budget of the task ends a longer wait.
        while sys.now_us() < deadline {}
        Ok(())
    }

    /// Runs one operation on the bus.
    fn operate(&mut self, operation: &mut Operation<'_, u8>) -> Result<(), B::Error> {
        let mut result = Ok(());
        if let Operation::Read(words) = operation {
            result = self.bus.read(words);
        }
        if let Operation::Write(words) = operation {
            result = self.bus.write(words);
        }
        if let Operation::Transfer(read, write) = operation {
            result = self.bus.transfer(read, write);
        }
        if let Operation::TransferInPlace(words) = operation {
            result = self.bus.transfer_in_place(words);
        }
        if let Operation::DelayNs(ns) = operation {
            result = self.delay(*ns);
        }
        result
    }

    fn run(&mut self, operations: &mut [Operation<'_, u8>]) -> Result<(), B::Error> {
        for operation in operations.iter_mut() {
            let result = self.operate(operation);
            if result.is_err() {
                return result;
            }
        }
        self.bus.flush()
    }
}

impl<B: SpiBus, S: Sys> spi::ErrorType for RemoteSpiDevice<'_, B, S> {
    type Error = DeviceError<B::Error>;
}

impl<B: SpiBus, S: Sys> SpiDevice for RemoteSpiDevice<'_, B, S> {
    fn transaction(
        &mut self,
        operations: &mut [Operation<'_, u8>],
    ) -> Result<(), DeviceError<B::Error>> {
        if let Err(error) = self.select.set_low() {
            return Err(DeviceError::ChipSelect(error));
        }
        let result = self.run(operations);
        let deselected = self.select.set_high();
        if let Err(error) = result {
            return Err(DeviceError::Bus(error));
        }
        if let Err(error) = deselected {
            return Err(DeviceError::ChipSelect(error));
        }
        Ok(())
    }
}
