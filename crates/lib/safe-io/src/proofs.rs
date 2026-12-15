// @relation(SPH-PORT-040, SPH-PORT-081, SPH-PORT-082, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Proof harnesses of the pin path (HA-PANIC-EVIDENCE). The port model records the last pin that
//! the server drove, and the task interface model gives any reply to a pin request.

use crate::gpio::{
    CODE_BAD_REQUEST, CODE_DONE, CODE_NOT_GRANTED, CODE_UNKNOWN, DeviceError, GpioServer,
    OP_SET_HIGH, OP_SET_LOW, Port, RemotePin, RemoteSpiDevice,
};
use embedded_hal::spi::{self, ErrorType, Operation, SpiBus, SpiDevice};
use hs_sophron_task::{OutputType, PinGrant, Start, Sys, Syscall, SyscallReturn, TaskIndex};

/// The number of grants in the harness of `decide`.
const GRANTS: usize = 3;

/// A port that records each pin that the server drives.
struct ModelPort {
    pins: u8,
    driven: Option<(u8, bool)>,
}

impl Port for ModelPort {
    fn pin_count(&self) -> u8 {
        self.pins
    }

    fn configure_output(&mut self, _pin: u8, _high: bool, _output: OutputType) {}

    fn set(&mut self, pin: u8, high: bool) {
        assert!(self.driven.is_none(), "one request drives one pin");
        self.driven = Some((pin, high));
    }
}

fn any_grant() -> PinGrant {
    PinGrant {
        port: kani::any(),
        pin: kani::any(),
        client: if kani::any() {
            Some(TaskIndex(kani::any()))
        } else {
            None
        },
        initial_high: kani::any(),
        output: if kani::any() {
            OutputType::PushPull
        } else {
            OutputType::OpenDrain
        },
    }
}

/// For any grants, sender, operation and payload of up to three bytes: no panic, and the server
/// drives a pin exactly when the operation is a known one, the payload names a port of the server
/// and a pin of that port, and a grant gives that pin to the sender. It then drives that pin to the
/// level of the operation, and replies with `CODE_DONE` (SPH-PORT-040).
/// @relation(SPH-PORT-040, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(4)]
fn decide_drives_only_a_granted_pin() {
    let grants: [PinGrant; GRANTS] = [any_grant(), any_grant(), any_grant()];
    let ports = [
        ModelPort {
            pins: kani::any(),
            driven: None,
        },
        ModelPort {
            pins: kani::any(),
            driven: None,
        },
    ];
    let mut server = GpioServer::new(ports, &grants, Start::Restart);
    let sender = TaskIndex(kani::any());
    let op: u16 = kani::any();
    let bytes: [u8; 3] = [kani::any(), kani::any(), kani::any()];
    let length: usize = kani::any();
    kani::assume(length <= 3);
    let payload = &bytes[..length];
    let code = server.decide(sender, op, payload);
    let ports = server.release();

    let known = op == OP_SET_LOW || op == OP_SET_HIGH;
    let mut driven = None;
    for (index, port) in ports.iter().enumerate() {
        if let Some(pin) = port.driven {
            assert!(driven.is_none());
            driven = Some((index, pin));
        }
    }
    if !known {
        assert_eq!(code, CODE_UNKNOWN);
        assert!(driven.is_none());
        return;
    }
    let mut valid = length == 2;
    let mut granted = false;
    if valid {
        let port = usize::from(bytes[0]);
        valid = port < ports.len() && bytes[1] < ports[port.min(1)].pins;
        for grant in grants.iter() {
            if grant.port == bytes[0] && grant.pin == bytes[1] && grant.client == Some(sender) {
                granted = true;
            }
        }
    }
    if !valid {
        assert_eq!(code, CODE_BAD_REQUEST);
        assert!(driven.is_none());
        return;
    }
    if !granted {
        assert_eq!(code, CODE_NOT_GRANTED);
        assert!(driven.is_none());
        return;
    }
    assert_eq!(code, CODE_DONE);
    assert_eq!(
        driven,
        Some((usize::from(bytes[0]), (bytes[1], op == OP_SET_HIGH)))
    );
}

/// A task interface whose GPIO driver gives any reply, and that records the order of the requests.
struct ModelSys {
    /// The requests, as `true` for a request to drive high.
    requests: core::cell::RefCell<[Option<bool>; 2]>,
}

impl Sys for ModelSys {
    fn syscall(&self, call: Syscall, _outbox: &[u8], _inbox: &mut [u8]) -> SyscallReturn {
        let Syscall::Send { op, .. } = call else {
            return SyscallReturn::Done;
        };
        let mut requests = self.requests.borrow_mut();
        let slot = usize::from(requests[0].is_some());
        requests[slot] = Some(op == OP_SET_HIGH);
        let replied: bool = kani::any();
        if !replied {
            return SyscallReturn::ReceiverFailed;
        }
        SyscallReturn::Reply {
            code: kani::any(),
            len: 0,
        }
    }

    fn log(&self, _label: &'static str, _value: i64) {}
}

/// A bus that records whether an operation reached it, and fails or succeeds at random.
struct ModelBus<'sys> {
    sys: &'sys ModelSys,
    reached: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BusFault;

impl spi::Error for BusFault {
    fn kind(&self) -> spi::ErrorKind {
        spi::ErrorKind::Other
    }
}

impl ErrorType for ModelBus<'_> {
    type Error = BusFault;
}

impl ModelBus<'_> {
    fn operate(&mut self) -> Result<(), BusFault> {
        assert_eq!(
            *self.sys.requests.borrow(),
            [Some(false), None],
            "the bus runs only after the chip select went low, and before it goes high"
        );
        self.reached = true;
        let ok: bool = kani::any();
        if ok {
            return Ok(());
        }
        Err(BusFault)
    }
}

impl SpiBus for ModelBus<'_> {
    fn read(&mut self, _words: &mut [u8]) -> Result<(), BusFault> {
        self.operate()
    }
    fn write(&mut self, _words: &[u8]) -> Result<(), BusFault> {
        self.operate()
    }
    fn transfer(&mut self, _read: &mut [u8], _write: &[u8]) -> Result<(), BusFault> {
        self.operate()
    }
    fn transfer_in_place(&mut self, _words: &mut [u8]) -> Result<(), BusFault> {
        self.operate()
    }
    fn flush(&mut self) -> Result<(), BusFault> {
        self.operate()
    }
}

/// For any reply of the GPIO driver and any result of the bus: no panic; an operation reaches the
/// bus only after the chip select went low; when the chip select does not go low, no operation
/// reaches the bus and the error is a chip select fault; when it went low, a request to drive it
/// high follows, also after a bus error; the transaction succeeds only when each part succeeded
/// (SPH-PORT-081, SPH-PORT-082).
/// @relation(SPH-PORT-081, SPH-PORT-082, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(3)]
fn the_chip_select_frames_the_transaction() {
    let sys = ModelSys {
        requests: core::cell::RefCell::new([None, None]),
    };
    let bus = ModelBus {
        sys: &sys,
        reached: false,
    };
    let pin = RemotePin::new(&sys, TaskIndex(1), 0, 9);
    let mut device = RemoteSpiDevice::new(bus, pin);
    let mut word = [0u8; 1];
    let result = device.transaction(&mut [Operation::Write(&[1]), Operation::Read(&mut word)]);
    let requests = *sys.requests.borrow();
    assert_eq!(
        requests[0],
        Some(false),
        "the first request drives the select low"
    );
    if requests[1].is_none() {
        assert!(matches_chip_select(&result));
        return;
    }
    assert_eq!(
        requests[1],
        Some(true),
        "the second request drives the select high"
    );
    if result.is_ok() {
        assert!(device.release().0.reached);
    }
}

fn matches_chip_select(result: &Result<(), DeviceError<BusFault>>) -> bool {
    if let Err(DeviceError::ChipSelect(_)) = result {
        return true;
    }
    false
}
