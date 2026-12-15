// @relation(SPH-PORT-032, SPH-PORT-040, SPH-PORT-081, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the GPIO driver task and its clients: the decisions against a model of the port, and a
//! client that drives a chip select through the driver task on the host port with the real kernel.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use embedded_hal::digital::OutputPin;
use embedded_hal::spi::{self, ErrorKind, ErrorType, Operation, SpiBus, SpiDevice};
use hs_sophron_host::{HostSys, RunEnd, System};
use hs_sophron_safe_io::gpio::{
    CODE_BAD_REQUEST, CODE_DONE, CODE_NOT_GRANTED, CODE_UNKNOWN, DeviceError, GpioServer,
    OP_SET_HIGH, OP_SET_LOW, PinError, Port, RemotePin, RemoteSpiDevice,
};
use hs_sophron_table::{Band, TableHeader, TaskEntry, encode};
use hs_sophron_task::{
    OutputPinHandle, OutputType, PinGrant, Received, SpiDeviceHandle, Start, Sys, TaskIndex,
};
use std::sync::Mutex;
use std::time::Duration;

const DRIVER: TaskIndex = TaskIndex(1);
const CLIENT: TaskIndex = TaskIndex(2);
const OTHER: TaskIndex = TaskIndex(3);
/// The limit of a run that ends when its clients have their results (SPH-HOST-013). The run ends
/// long before it; the limit bounds only a run that hangs.
const LIMIT: Duration = Duration::from_secs(10);
const SELECT: u8 = 9;

/// The events on the port and on the bus, in order, for the tests that read them.
static EVENTS: Mutex<Vec<Event>> = Mutex::new(Vec::new());

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Output(u8, u8, bool, OutputType),
    Level(u8, u8, bool),
    Byte(u8),
}

fn record(event: Event) {
    EVENTS.lock().unwrap().push(event);
}

struct ModelPort {
    port: u8,
    pins: u8,
}

impl Port for ModelPort {
    fn pin_count(&self) -> u8 {
        self.pins
    }

    fn configure_output(&mut self, pin: u8, high: bool, output: OutputType) {
        record(Event::Output(self.port, pin, high, output));
    }

    fn set(&mut self, pin: u8, high: bool) {
        record(Event::Level(self.port, pin, high));
    }
}

const PORT: u8 = 1;

const GRANTS: [PinGrant; 1] = [PinGrant {
    port: PORT,
    pin: SELECT,
    client: Some(CLIENT),
    initial_high: true,
    output: OutputType::PushPull,
}];

/// Two ports of 16 pins; the grant is on the second.
fn ports() -> [ModelPort; 2] {
    [
        ModelPort { port: 0, pins: 16 },
        ModelPort {
            port: PORT,
            pins: 16,
        },
    ]
}

/// The decision tests share the event log with the host test, so each takes this lock.
static SERIAL: Mutex<()> = Mutex::new(());

/// @relation(SPH-PORT-040, scope=function, role=Verifies)
#[test]
fn each_granted_pin_starts_as_an_output_at_its_level() {
    let _serial = SERIAL.lock().unwrap();
    EVENTS.lock().unwrap().clear();
    let _server = GpioServer::new(ports(), &GRANTS, Start::Boot);
    assert_eq!(
        *EVENTS.lock().unwrap(),
        [Event::Output(PORT, SELECT, true, OutputType::PushPull)]
    );
}

/// An LED that is on when its pin is low starts off: high, and open drain, because its anode can be
/// at a supply above that of the chip. A supply enable with no client starts on, and no task drives it.
/// @relation(SPH-PORT-040, scope=function, role=Verifies)
#[test]
fn a_pin_with_no_client_holds_its_initial_level_and_output_type() {
    let _serial = SERIAL.lock().unwrap();
    EVENTS.lock().unwrap().clear();
    let grants = [
        PinGrant {
            port: 0,
            pin: 5,
            client: Some(CLIENT),
            initial_high: true,
            output: OutputType::OpenDrain,
        },
        PinGrant {
            port: PORT,
            pin: 11,
            client: None,
            initial_high: true,
            output: OutputType::PushPull,
        },
    ];
    let mut server = GpioServer::new(ports(), &grants, Start::Boot);
    assert_eq!(
        *EVENTS.lock().unwrap(),
        [
            Event::Output(0, 5, true, OutputType::OpenDrain),
            Event::Output(PORT, 11, true, OutputType::PushPull),
        ]
    );
    EVENTS.lock().unwrap().clear();
    for sender in [CLIENT, OTHER, DRIVER] {
        assert_eq!(
            server.decide(sender, OP_SET_LOW, &[PORT, 11]),
            CODE_NOT_GRANTED,
            "{sender:?}"
        );
    }
    assert_eq!(server.decide(CLIENT, OP_SET_LOW, &[0, 5]), CODE_DONE);
    assert_eq!(*EVENTS.lock().unwrap(), [Event::Level(0, 5, false)]);
}

/// @relation(SPH-PORT-040, scope=function, role=Verifies)
#[test]
fn a_restarted_driver_keeps_the_pin_levels_of_its_clients() {
    let _serial = SERIAL.lock().unwrap();
    EVENTS.lock().unwrap().clear();
    let mut server = GpioServer::new(ports(), &GRANTS, Start::Restart);
    assert!(
        EVENTS.lock().unwrap().is_empty(),
        "a restart sets no pin: {:?}",
        EVENTS.lock().unwrap()
    );
    assert_eq!(
        server.decide(CLIENT, OP_SET_LOW, &[PORT, SELECT]),
        CODE_DONE
    );
    assert_eq!(
        *EVENTS.lock().unwrap(),
        [Event::Level(PORT, SELECT, false)],
        "the client still drives its pin"
    );
}

/// @relation(SPH-PORT-040, scope=function, role=Verifies)
#[test]
fn the_client_drives_its_granted_pin() {
    let _serial = SERIAL.lock().unwrap();
    let mut server = GpioServer::new(ports(), &GRANTS, Start::Boot);
    EVENTS.lock().unwrap().clear();
    assert_eq!(
        server.decide(CLIENT, OP_SET_LOW, &[PORT, SELECT]),
        CODE_DONE
    );
    assert_eq!(
        server.decide(CLIENT, OP_SET_HIGH, &[PORT, SELECT]),
        CODE_DONE
    );
    assert_eq!(
        *EVENTS.lock().unwrap(),
        [
            Event::Level(PORT, SELECT, false),
            Event::Level(PORT, SELECT, true)
        ]
    );
}

/// @relation(SPH-PORT-040, scope=function, role=Verifies)
#[test]
fn a_pin_that_the_system_does_not_grant_is_refused() {
    let _serial = SERIAL.lock().unwrap();
    let mut server = GpioServer::new(ports(), &GRANTS, Start::Boot);
    EVENTS.lock().unwrap().clear();
    assert_eq!(
        server.decide(OTHER, OP_SET_LOW, &[PORT, SELECT]),
        CODE_NOT_GRANTED,
        "another task"
    );
    assert_eq!(
        server.decide(CLIENT, OP_SET_LOW, &[PORT, 5]),
        CODE_NOT_GRANTED,
        "another pin, for example a console pin"
    );
    assert_eq!(
        server.decide(CLIENT, OP_SET_LOW, &[0, SELECT]),
        CODE_NOT_GRANTED,
        "the same pin of another port"
    );
    assert!(EVENTS.lock().unwrap().is_empty(), "no pin changes");
}

/// @relation(SPH-PORT-040, scope=function, role=Verifies)
#[test]
fn a_malformed_request_is_refused() {
    let _serial = SERIAL.lock().unwrap();
    let mut server = GpioServer::new(ports(), &GRANTS, Start::Boot);
    EVENTS.lock().unwrap().clear();
    assert_eq!(server.decide(CLIENT, OP_SET_LOW, &[]), CODE_BAD_REQUEST);
    assert_eq!(
        server.decide(CLIENT, OP_SET_LOW, &[SELECT]),
        CODE_BAD_REQUEST
    );
    assert_eq!(
        server.decide(CLIENT, OP_SET_LOW, &[PORT, SELECT, 0]),
        CODE_BAD_REQUEST
    );
    assert_eq!(
        server.decide(CLIENT, OP_SET_LOW, &[PORT, 16]),
        CODE_BAD_REQUEST
    );
    assert_eq!(
        server.decide(CLIENT, OP_SET_LOW, &[2, SELECT]),
        CODE_BAD_REQUEST,
        "a port that the driver does not own"
    );
    assert_eq!(server.decide(CLIENT, 7, &[PORT, SELECT]), CODE_UNKNOWN);
    assert!(EVENTS.lock().unwrap().is_empty());
}

/// A bus that records each byte it sends, and answers with the byte plus one. It fails each byte
/// after `fail_after` bytes.
struct ModelBus {
    fail_after: Option<usize>,
    sent: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BusFault;

impl spi::Error for BusFault {
    fn kind(&self) -> ErrorKind {
        ErrorKind::Overrun
    }
}

impl ErrorType for ModelBus {
    type Error = BusFault;
}

impl ModelBus {
    fn exchange(&mut self, byte: u8) -> Result<u8, BusFault> {
        if self.fail_after == Some(self.sent) {
            return Err(BusFault);
        }
        self.sent += 1;
        record(Event::Byte(byte));
        Ok(byte.wrapping_add(1))
    }
}

impl SpiBus for ModelBus {
    fn read(&mut self, words: &mut [u8]) -> Result<(), BusFault> {
        for word in words {
            *word = self.exchange(0)?;
        }
        Ok(())
    }

    fn write(&mut self, words: &[u8]) -> Result<(), BusFault> {
        for word in words {
            self.exchange(*word)?;
        }
        Ok(())
    }

    fn transfer(&mut self, read: &mut [u8], write: &[u8]) -> Result<(), BusFault> {
        for (slot, word) in read.iter_mut().zip(write) {
            *slot = self.exchange(*word)?;
        }
        Ok(())
    }

    fn transfer_in_place(&mut self, words: &mut [u8]) -> Result<(), BusFault> {
        for word in words {
            *word = self.exchange(*word)?;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), BusFault> {
        Ok(())
    }
}

/// The budget, the period budget and the period of each task, in microseconds: the limit of a run.
/// The port charges a stall of the host to the task that runs (SPH-HOST-004), so a short budget lets
/// a loaded host fault a task before it has its result. These tests do not test a budget.
const TASK_BUDGET_US: u32 = 10_000_000;

fn entry(band: Band, priority: u8, send_mask: hs_sophron_task::TaskMask) -> TaskEntry {
    TaskEntry {
        name: [0; 16],
        band,
        priority,
        first_region: 0,
        region_count: 0,
        restart_times: 0,
        restart_window_s: 0,
        budget_us: TASK_BUDGET_US,
        stack_bytes: 64 * 1024,
        send_mask,
        post_mask: 0,
        period_us: TASK_BUDGET_US,
        period_budget_us: TASK_BUDGET_US,
        grants: 0,
    }
}

/// The supervisor, the GPIO driver task, the client and a second task. Both may send to the driver.
fn table() -> Vec<u8> {
    let header = TableHeader {
        task_count: 0,
        irq_count: 0,
        region_count: 0,
        region_limit: 0,
        mpu_flags: 0,
        supervisor: 0,
        fault_bits: 1 << 31,
        debug_image: false,
        core: 0,
        task_capacity: hs_sophron_task::TASK_CAPACITY,
        interrupt_capacity: hs_sophron_task::INTERRUPT_CAPACITY,
    };
    let tasks = [
        entry(Band::Safety, 0, 0),
        entry(Band::Qm, 1, 0),
        entry(Band::Qm, 2, 1 << 1),
        entry(Band::Qm, 3, 1 << 1),
    ];
    let mut buffer = vec![0u8; 4096];
    let len = encode(&header, &tasks, &[], &[], &mut buffer).expect("table encodes");
    buffer.truncate(len);
    buffer
}

fn idle(sys: &HostSys, _start: Start) {
    loop {
        sys.recv(0, false);
    }
}

fn driver(sys: &HostSys, _start: Start) {
    let mut server = GpioServer::new(ports(), &GRANTS, Start::Boot);
    loop {
        if let Received::Request(request) = sys.recv(0, true) {
            server.handle(sys, &request);
        }
    }
}

/// What the client observed.
#[derive(Debug, PartialEq, Eq)]
struct Observed {
    answer: [u8; 2],
    bus_error: Option<DeviceError<BusFault>>,
}

static OBSERVED: Mutex<Option<Observed>> = Mutex::new(None);
static FOREIGN: Mutex<Option<Result<(), PinError>>> = Mutex::new(None);
static FOREIGN_DEVICE: Mutex<Option<Result<(), DeviceError<BusFault>>>> = Mutex::new(None);
static DELAYED_US: Mutex<Option<u64>> = Mutex::new(None);

/// Reads a register through the device, then makes a transaction that the bus fails.
fn client(sys: &HostSys, _start: Start) {
    let mut answer = [0; 2];
    let bus_error;
    {
        let bus = ModelBus {
            fail_after: Some(3),
            sent: 0,
        };
        let device = SpiDeviceHandle::from_start_code(DRIVER, PORT, SELECT, 3, 8_000_000);
        let select = RemotePin::select_of(sys, &device);
        let mut device = RemoteSpiDevice::new(bus, select);
        device
            .transaction(&mut [Operation::Write(&[0xF2]), Operation::Read(&mut answer)])
            .expect("the read completes");
        bus_error = device.write(&[1, 2]).err();
    }
    {
        let bus = ModelBus {
            fail_after: None,
            sent: 0,
        };
        let device = SpiDeviceHandle::from_start_code(DRIVER, PORT, SELECT, 3, 8_000_000);
        let mut device = RemoteSpiDevice::new(bus, RemotePin::select_of(sys, &device));
        let before = sys.now_us();
        device
            .transaction(&mut [Operation::DelayNs(3_000_500)])
            .expect("the delay completes");
        *DELAYED_US.lock().unwrap() = Some(sys.now_us() - before);
    }
    *OBSERVED.lock().unwrap() = Some(Observed { answer, bus_error });
    idle(sys, Start::Boot);
}

/// A task that the system does not grant the chip select, as a pin and as the select of a device.
fn foreign(sys: &HostSys, _start: Start) {
    let result = RemotePin::new(sys, DRIVER, PORT, SELECT).set_low();
    *FOREIGN.lock().unwrap() = Some(result);
    let bus = ModelBus {
        fail_after: None,
        sent: 0,
    };
    let mut device = RemoteSpiDevice::new(bus, RemotePin::new(sys, DRIVER, PORT, SELECT));
    *FOREIGN_DEVICE.lock().unwrap() = Some(device.write(&[0x77]));
    idle(sys, Start::Boot);
}

/// @relation(SPH-PORT-032, SPH-PORT-040, SPH-PORT-081, SPH-PORT-082, SPH-PORT-083, scope=function, role=Verifies)
#[test]
fn the_chip_select_frames_each_transaction_through_the_driver_task() {
    let _serial = SERIAL.lock().unwrap();
    EVENTS.lock().unwrap().clear();
    let system = System::new(&table(), vec![idle, driver, client, foreign]);
    let report = system.run_until(LIMIT, || {
        OBSERVED.try_lock().is_ok_and(|value| value.is_some())
            && FOREIGN_DEVICE.try_lock().is_ok_and(|value| value.is_some())
    });
    assert_eq!(report.end, RunEnd::Stopped, "both clients finished");
    let observed = OBSERVED
        .lock()
        .unwrap()
        .take()
        .expect("the client finished");
    assert_eq!(observed.answer, [1, 1]);
    assert_eq!(observed.bus_error, Some(DeviceError::Bus(BusFault)));
    assert_eq!(
        spi::Error::kind(&observed.bus_error.unwrap()),
        ErrorKind::Overrun
    );
    assert_eq!(*FOREIGN.lock().unwrap(), Some(Err(PinError::NotGranted)));
    assert_eq!(
        *FOREIGN_DEVICE.lock().unwrap(),
        Some(Err(DeviceError::ChipSelect(PinError::NotGranted))),
        "a chip select that does not go low ends the transaction (SPH-PORT-082)"
    );
    let delayed = DELAYED_US.lock().unwrap().expect("the delay ran");
    assert!(
        delayed >= 3_001,
        "the delay waits at least its value, rounded up: {delayed} us (SPH-PORT-083)"
    );
    let events: Vec<Event> = EVENTS.lock().unwrap().clone();
    assert_eq!(
        events,
        [
            Event::Output(PORT, SELECT, true, OutputType::PushPull),
            Event::Level(PORT, SELECT, false),
            Event::Byte(0xF2),
            Event::Byte(0),
            Event::Byte(0),
            Event::Level(PORT, SELECT, true),
            Event::Level(PORT, SELECT, false),
            Event::Level(PORT, SELECT, true),
            Event::Level(PORT, SELECT, false),
            Event::Level(PORT, SELECT, true),
        ],
        "the select is low for the operations only, and goes high after a bus error; the refused \
         device puts no byte on the bus"
    );
}

/// A driver that drives each pin low, and refuses to drive it high.
fn half_driver(sys: &HostSys, _start: Start) {
    loop {
        if let Received::Request(request) = sys.recv(0, true) {
            let mut code = CODE_DONE;
            if request.op == OP_SET_HIGH {
                code = CODE_NOT_GRANTED;
            }
            let _ = sys.reply(request.sender, code, &[]);
        }
    }
}

static DESELECT: Mutex<Option<Result<(), DeviceError<BusFault>>>> = Mutex::new(None);

fn deselect_client(sys: &HostSys, _start: Start) {
    let bus = ModelBus {
        fail_after: None,
        sent: 0,
    };
    let mut device = RemoteSpiDevice::new(bus, RemotePin::new(sys, DRIVER, PORT, SELECT));
    let result = device.write(&[0x55]);
    *DESELECT.lock().unwrap() = Some(result);
    idle(sys, Start::Boot);
}

/// @relation(SPH-PORT-082, scope=function, role=Verifies)
#[test]
fn a_chip_select_that_does_not_go_high_is_a_chip_select_fault() {
    let _serial = SERIAL.lock().unwrap();
    EVENTS.lock().unwrap().clear();
    let system = System::new(&table(), vec![idle, half_driver, deselect_client, idle]);
    let report = system.run_until(LIMIT, || {
        DESELECT.try_lock().is_ok_and(|value| value.is_some())
    });
    assert_eq!(report.end, RunEnd::Stopped, "the client finished");
    let result = DESELECT
        .lock()
        .unwrap()
        .take()
        .expect("the client finished");
    assert_eq!(result, Err(DeviceError::ChipSelect(PinError::NotGranted)));
    assert_eq!(
        *EVENTS.lock().unwrap(),
        [Event::Byte(0x55)],
        "the write ran"
    );
}

/// @relation(SPH-PORT-082, scope=function, role=Verifies)
#[test]
fn a_refused_chip_select_is_a_chip_select_fault() {
    let error: DeviceError<BusFault> = DeviceError::ChipSelect(PinError::NotGranted);
    assert_eq!(spi::Error::kind(&error), ErrorKind::ChipSelectFault);
}

/// A bank of 48 pins, as on the RP2350B, serves a pin above 15 and refuses a pin at its count
/// (SPH-BLD-033, SPH-PORT-040).
/// @relation(SPH-PORT-040, SPH-BLD-033, scope=function, role=Verifies)
#[test]
fn a_bank_serves_each_of_its_pins_and_no_other() {
    let _serial = SERIAL.lock().unwrap();
    let grants = [PinGrant {
        port: 0,
        pin: 43,
        client: Some(CLIENT),
        initial_high: true,
        output: OutputType::PushPull,
    }];
    let mut server = GpioServer::new([ModelPort { port: 0, pins: 48 }], &grants, Start::Boot);
    EVENTS.lock().unwrap().clear();
    assert_eq!(server.decide(CLIENT, OP_SET_LOW, &[0, 43]), CODE_DONE);
    assert_eq!(
        server.decide(CLIENT, OP_SET_LOW, &[0, 48]),
        CODE_BAD_REQUEST
    );
    assert_eq!(*EVENTS.lock().unwrap(), vec![Event::Level(0, 43, false)]);
}

/// The remote pin of an output pin handle names the driver, the port and the pin of the handle.
/// @relation(SPH-PORT-040, scope=function, role=Verifies)
#[test]
fn an_output_pin_handle_gives_the_remote_pin_of_its_driver() {
    let handle = OutputPinHandle::from_start_code(DRIVER, PORT, 5);
    assert_eq!(
        (handle.driver(), handle.port(), handle.pin()),
        (DRIVER, PORT, 5)
    );
}
