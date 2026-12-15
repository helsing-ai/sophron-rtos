// @relation(SPH-DRV-STM32L4-001, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the start, the transmission, the reception, the health report and the restart of the
//! bxCAN driver against a model of the controller.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::integer_division,
    missing_docs,
    reason = "test code; the model of the controller follows RM0394, chapter 45"
)]

mod model;

use hs_sophron_stm32l4_bxcan::regs::*;
use hs_sophron_stm32l4_bxcan::{
    BitTiming, Bxcan, Config, Error, Filter, Frame, Health, MAX_DATA, MAX_ID, Operation, Registers,
    max_reads,
};
use model::{Access, BTR_RESET_VALUE, BusFrame, Mode, Model};

/// The kernel clock of CAN1: PCLK1 at 80 MHz.
const PCLK1_HZ: u32 = 80_000_000;

/// The node ID of the DroneCAN node of the tests.
const NODE_ID: u32 = 42;

/// The filter of a DroneCAN node: the service requests addressed to node 42. In the 29-bit
/// identifier of a DroneCAN frame, bit 7 is 1 for a service frame, bit 15 is 1 for a request, and
/// bits 14:8 hold the destination node ID. The driver holds no knowledge of this layout; the
/// owner gives the identifier and the mask.
const SERVICE_REQUESTS_TO_NODE: Filter = Filter {
    id: (1 << 15) | (NODE_ID << 8) | (1 << 7),
    mask: (1 << 15) | (0x7F << 8) | (1 << 7),
};

/// A DroneCAN service request with `data_type`, from `source` to `destination`, at priority 30.
fn service_request(data_type: u32, destination: u32, source: u32) -> u32 {
    (30 << 24) | (data_type << 16) | (1 << 15) | (destination << 8) | (1 << 7) | source
}

/// A DroneCAN message broadcast of `data_type` from `source`, at priority 24.
fn message(data_type: u32, source: u32) -> u32 {
    (24 << 24) | (data_type << 8) | source
}

fn timing() -> BitTiming {
    BitTiming::compute(PCLK1_HZ, 1_000_000, 875).expect("80 MHz gives 1 Mbit/s")
}

fn config(filter: Filter) -> Config {
    Config {
        timing: timing(),
        filter,
        wake_on_receive: false,
    }
}

fn started_with(mut model: Model, filter: Filter) -> (Model, Bxcan) {
    let bxcan = Bxcan::start(&mut model, &config(filter)).expect("the controller starts");
    model.accesses.clear();
    model.write_modes.clear();
    (model, bxcan)
}

fn started() -> (Model, Bxcan) {
    started_with(Model::new(), Filter::ALL)
}

fn frame(id: u32, data: &[u8]) -> Frame {
    Frame::new(id, data).expect("a valid frame")
}

// The model reports each action that the manual forbids. A test that ends with one fails.
fn assert_no_violation(model: &Model) {
    assert!(
        model.violations.is_empty(),
        "the driver broke the manual: {:?}",
        model.violations
    );
}

/// The start sequence from the reset state: INRQ with SLEEP cleared, a wait for INAK with SLAK
/// clear, the abort of the mailboxes, the clear of FIFO 0, the options, the interrupt enables, the
/// bit timing and the filter, the read-back, then INRQ cleared and a wait for INAK and SLAK clear.
///
/// @relation(SPH-DRV-STM32L4-001, SPH-DRV-STM32L4-004, SPH-DRV-STM32L4-006, SPH-DRV-STM32L4-022, SPH-DRV-STM32L4-005, scope=function, role=Verifies)
#[test]
fn start_from_reset_writes_the_configuration_in_initialisation_mode_and_leaves_it() {
    let mut model = Model::new();
    let bxcan = Bxcan::start(&mut model, &config(Filter::ALL)).expect("the controller starts");
    assert_no_violation(&model);
    assert_eq!(model.mode, Mode::Normal);
    assert!(bxcan.is_normal(&mut model));
    let filter = Filter::ALL.registers().expect("a valid filter");
    let expected = vec![
        (MCR, MCR_DBF | MCR_INRQ),
        (TSR, TSR_ABRQ_ALL),
        (RF0R, RF0R_FOVR | RF0R_FULL),
        (MCR, MCR_INRQ | MCR_TXFP | MCR_RFLM | MCR_ABOM),
        (IER, 0),
        (BTR, 0x001C_0004),
        (FMR, FMR_RESERVED | FMR_FINIT),
        (FA1R, 0),
        (FM1R, 0),
        (FS1R, BANK0),
        (FFA1R, 0),
        (F0R1, filter.0),
        (F0R2, filter.1),
        (FA1R, BANK0),
        (FMR, FMR_RESERVED),
        (MCR, MCR_TXFP | MCR_RFLM | MCR_ABOM),
    ];
    assert_eq!(model.writes(), expected);
    // Each configuration write came while INAK read 1 and SLAK read 0.
    for (offset, mode) in &model.write_modes {
        let first_or_last = model.write_modes.first() == Some(&(*offset, *mode))
            || model.write_modes.last() == Some(&(*offset, *mode));
        if !first_or_last {
            assert_eq!(*mode, Mode::Initialisation, "write of {offset:#x}");
        }
    }
    assert_eq!(model.mcr & (MCR_NART | MCR_TTCM | MCR_DBF), 0);
    assert_eq!(model.btr, 0x001C_0004);
    assert_eq!(model.fmr, FMR_RESERVED);
}

/// The read-back reads each value that the configuration wrote, after the last write and before
/// INRQ is cleared.
///
/// @relation(SPH-DRV-STM32L4-006, scope=function, role=Verifies)
#[test]
fn start_reads_back_each_written_value_before_it_clears_inrq() {
    let mut model = Model::new();
    Bxcan::start(&mut model, &config(Filter::ALL)).expect("the controller starts");
    let last_filter_write = model
        .accesses
        .iter()
        .rposition(|access| *access == Access::Write(FMR, FMR_RESERVED))
        .expect("FINIT cleared");
    let leave = model
        .accesses
        .iter()
        .rposition(|access| matches!(access, Access::Write(MCR, _)))
        .expect("INRQ cleared");
    let checked: Vec<u32> = model.accesses[last_filter_write..leave]
        .iter()
        .filter_map(|access| match access {
            Access::Read(offset) => Some(*offset),
            Access::Write(..) => None,
        })
        .collect();
    assert_eq!(
        checked,
        vec![MCR, IER, BTR, FMR, FM1R, FS1R, FFA1R, FA1R, F0R1, F0R2]
    );
}

/// From the state that a bootloader can leave (normal mode, other options, interrupts enabled,
/// silent and loopback mode, other filters, frames in FIFO 0, a pending mailbox), the start gives
/// the same configuration as from reset, empties FIFO 0, aborts the mailbox, and sends nothing of
/// the earlier user.
///
/// @relation(SPH-DRV-STM32L4-009, SPH-DRV-STM32L4-022, SPH-DRV-STM32L4-010, scope=function, role=Verifies)
#[test]
fn start_after_the_bootloader_gives_the_same_configuration_as_from_reset() {
    let (mut fresh, _) = started();
    let (mut used, bxcan) = started_with(Model::after_bootloader(), Filter::ALL);
    assert_no_violation(&used);
    for offset in [MCR, IER, BTR, FMR, FM1R, FS1R, FFA1R, FA1R, F0R1, F0R2] {
        assert_eq!(used.read(offset), fresh.read(offset), "offset {offset:#x}");
    }
    assert!(used.fifo.is_empty());
    assert!(!used.overrun);
    assert_eq!(used.pending(), 0);
    used.run_bus();
    assert!(used.bus.is_empty());
    assert_eq!(bxcan.receive(&mut used), Ok(None));
}

/// A controller in Sleep mode with SLEEP set enters initialisation mode only when SLEEP is
/// cleared with the request: the start never waits on a controller that stays asleep.
///
/// @relation(SPH-DRV-STM32L4-004, scope=function, role=Verifies)
#[test]
fn start_clears_sleep_with_the_initialisation_request() {
    let mut model = Model::new();
    assert_eq!(model.mode, Mode::Sleep);
    Bxcan::start(&mut model, &config(Filter::ALL)).expect("the controller starts");
    let first = model.writes()[0];
    assert_eq!(first.0, MCR);
    assert_eq!(first.1 & (MCR_INRQ | MCR_SLEEP), MCR_INRQ);
}

/// Each refused configuration gives its error with no register access.
///
/// @relation(SPH-DRV-STM32L4-003, scope=function, role=Verifies)
#[test]
fn start_refuses_each_configuration_that_the_registers_cannot_hold_with_no_access() {
    let bit = |prescaler, segment1, segment2, jump_width| BitTiming {
        prescaler,
        segment1,
        segment2,
        jump_width,
    };
    let refused_timings = [
        // A field that CAN_BTR cannot hold.
        bit(0, 13, 2, 1),
        bit(1025, 13, 2, 1),
        bit(5, 17, 2, 1),
        bit(5, 13, 9, 1),
        bit(5, 13, 2, 5),
        // A jump width that is not smaller than BS2.
        bit(5, 13, 2, 2),
        bit(5, 15, 1, 1),
        // A sample point outside 75 % to 87.5 %: 10 / 16 and 17 / 19.
        bit(5, 9, 6, 1),
        bit(5, 16, 2, 1),
    ];
    for timing in refused_timings {
        assert_refused(timing, Filter::ALL, Error::Timing);
    }
    let wide_id = Filter {
        id: 1 << 29,
        mask: 0,
    };
    let wide_mask = Filter {
        id: 0,
        mask: 1 << 29,
    };
    assert_refused(timing(), wide_id, Error::Filter);
    assert_refused(timing(), wide_mask, Error::Filter);
}

fn assert_refused(timing: BitTiming, filter: Filter, error: Error) {
    let mut model = Model::new();
    let result = Bxcan::start(
        &mut model,
        &Config {
            timing,
            filter,
            wake_on_receive: false,
        },
    );
    assert_eq!(result, Err(error), "{timing:?} {filter:?}");
    assert!(model.accesses.is_empty(), "{timing:?} {filter:?}");
}

/// A value that the controller does not take makes the start fail with INRQ at 1 and the
/// controller in initialisation mode, for each register of the read-back.
///
/// @relation(SPH-DRV-STM32L4-006, SPH-DRV-STM32L4-008, scope=function, role=Verifies)
#[test]
fn a_value_that_reads_back_different_fails_the_start_and_leaves_the_controller_off_the_bus() {
    let stuck = [
        (MCR, (MCR_TXFP, 0)),
        (MCR, (0, MCR_NART)),
        (IER, (0, 1)),
        (BTR, (0, 1 << 31)),
        (BTR, (0x4, 0)),
        (FMR, (0, FMR_FINIT)),
        (FM1R, (0, BANK0)),
        (FS1R, (BANK0, 0)),
        (FFA1R, (0, BANK0)),
        (FA1R, (0, 0b10)),
        (F0R1, (0, 1 << 20)),
        (F0R2, (0b100, 0)),
    ];
    for (offset, bits) in stuck {
        let mut model = Model::new();
        model.stuck.insert(offset, bits);
        let result = Bxcan::start(&mut model, &config(Filter::ALL));
        assert_eq!(result, Err(Error::Configuration), "offset {offset:#x}");
        assert_eq!(model.mode, Mode::Initialisation, "offset {offset:#x}");
        assert_ne!(model.mcr & MCR_INRQ, 0, "offset {offset:#x}");
    }
}

/// A CAN_BTR that ignores the write makes the start fail: the reset value differs.
///
/// @relation(SPH-DRV-STM32L4-006, SPH-DRV-STM32L4-008, scope=function, role=Verifies)
#[test]
fn a_bit_timing_that_the_controller_ignores_fails_the_start() {
    let mut model = Model::new();
    model.ignored.insert(BTR);
    let result = Bxcan::start(&mut model, &config(Filter::ALL));
    assert_eq!(result, Err(Error::Configuration));
    assert_eq!(model.btr, BTR_RESET_VALUE);
    assert_eq!(model.mode, Mode::Initialisation);
}

/// A controller that never acknowledges initialisation mode, for example while a transfer never
/// ends, gives a timeout after a bounded number of reads.
///
/// @relation(SPH-DRV-STM32L4-007, SPH-DRV-STM32L4-008, scope=function, role=Verifies)
#[test]
fn a_controller_that_never_enters_initialisation_mode_gives_a_timeout_within_the_bound() {
    let mut model = Model::new();
    model.mode = Mode::Normal;
    model.mcr = 0;
    model.busy = true;
    let result = Bxcan::start(&mut model, &config(Filter::ALL));
    assert_eq!(result, Err(Error::Timeout));
    assert!(model.reads() <= max_reads(Operation::Start));
    assert_ne!(model.mcr & MCR_INRQ, 0);
}

/// A bus that is never idle keeps the controller from normal mode: the start gives a timeout
/// after a bounded number of reads, and leaves INRQ at 1.
///
/// @relation(SPH-DRV-STM32L4-007, SPH-DRV-STM32L4-008, scope=function, role=Verifies)
#[test]
fn a_bus_that_is_never_idle_gives_a_timeout_and_leaves_inrq_set() {
    let mut model = Model::new();
    model.bus_idle = false;
    let result = Bxcan::start(&mut model, &config(Filter::ALL));
    assert_eq!(result, Err(Error::Timeout));
    assert!(model.reads() <= max_reads(Operation::Start));
    assert_ne!(model.mcr & MCR_INRQ, 0);
    assert_eq!(model.mode, Mode::Initialisation);
    assert_no_violation(&model);
}

/// A release of the output mailbox that the hardware never completes gives a timeout.
///
/// @relation(SPH-DRV-STM32L4-007, scope=function, role=Verifies)
#[test]
fn a_release_that_never_completes_gives_a_timeout_within_the_bound() {
    let (mut model, bxcan) = started();
    assert!(model.deliver(&BusFrame::extended(0x10, &[1])));
    model.stuck_release = true;
    model.accesses.clear();
    assert_eq!(bxcan.receive(&mut model), Err(Error::Timeout));
    assert!(model.reads() <= max_reads(Operation::Receive));
}

/// The bound of each operation holds on the normal path.
///
/// @relation(SPH-DRV-STM32L4-007, scope=function, role=Verifies)
#[test]
fn each_operation_reads_at_most_its_bound() {
    let mut model = Model::after_bootloader();
    let bxcan = Bxcan::start(&mut model, &config(Filter::ALL)).expect("the controller starts");
    assert!(model.reads() <= max_reads(Operation::Start));
    assert!(model.deliver(&BusFrame::extended(0x10, &[1])));
    model.accesses.clear();
    let _ = bxcan.transmit(&mut model, &frame(1, &[1]));
    assert_reads_within(&mut model, Operation::Transmit);
    let _ = bxcan.receive(&mut model);
    assert_reads_within(&mut model, Operation::Receive);
    let _ = bxcan.health(&mut model);
    assert_reads_within(&mut model, Operation::Health);
    let _ = bxcan.is_normal(&mut model);
    assert_reads_within(&mut model, Operation::IsNormal);
    model.master_reset();
    bxcan.recover(&mut model).expect("the restart succeeds");
    assert_reads_within(&mut model, Operation::Recover);
}

fn assert_reads_within(model: &mut Model, operation: Operation) {
    assert!(model.reads() <= max_reads(operation), "{operation:?}");
    model.accesses.clear();
}

/// Three frames go into the three mailboxes and onto the bus in the order of the requests, whatever
/// their identifiers; a fourth request finds no empty mailbox.
///
/// @relation(SPH-DRV-STM32L4-001, SPH-DRV-STM32L4-016, scope=function, role=Verifies)
#[test]
fn transmit_fills_the_three_mailboxes_and_the_bus_sees_the_request_order() {
    let (mut model, bxcan) = started();
    let frames = [
        frame(0x1F00_0000, &[1]),
        frame(0x0000_0001, &[2, 2]),
        frame(0x0800_0000, &[3, 3, 3]),
    ];
    for one in &frames {
        bxcan.transmit(&mut model, one).expect("a mailbox is empty");
    }
    assert_eq!(model.pending(), 3);
    assert_eq!(bxcan.transmit(&mut model, &frame(5, &[])), Err(Error::Full));
    model.run_bus();
    let sent: Vec<u32> = model.bus.iter().map(|sent| sent.id).collect();
    assert_eq!(sent, vec![0x1F00_0000, 0x0000_0001, 0x0800_0000]);
    assert_no_violation(&model);
}

/// The order holds when the mailboxes are used again out of their number order: a frame in
/// mailbox 0 that is requested after a frame in mailbox 1 goes out after it.
///
/// @relation(SPH-DRV-STM32L4-001, SPH-DRV-STM32L4-016, scope=function, role=Verifies)
#[test]
fn transmit_keeps_the_request_order_when_a_lower_mailbox_is_used_again() {
    let (mut model, bxcan) = started();
    for id in [10, 11, 12] {
        bxcan
            .transmit(&mut model, &frame(id, &[]))
            .expect("a mailbox is empty");
    }
    assert!(model.send_one());
    bxcan
        .transmit(&mut model, &frame(1, &[]))
        .expect("mailbox 0 is empty");
    model.run_bus();
    let sent: Vec<u32> = model.bus.iter().map(|sent| sent.id).collect();
    assert_eq!(sent, vec![10, 11, 12, 1]);
    assert_no_violation(&model);
}

/// The mailbox holds the identifier word, the DLC and the data words, and TXRQ comes with the last
/// write, after the data.
///
/// @relation(SPH-DRV-STM32L4-016, SPH-DRV-STM32L4-017, SPH-DRV-STM32L4-001, scope=function, role=Verifies)
#[test]
fn transmit_writes_the_data_first_and_the_identifier_with_txrq_last() {
    let (mut model, bxcan) = started();
    bxcan
        .transmit(&mut model, &frame(0x1234_5678, &[1, 2, 3, 4, 5]))
        .expect("a mailbox is empty");
    assert_eq!(
        model.writes(),
        vec![
            (TI0R + 4, 5),
            (TI0R + 8, 0x0403_0201),
            (TI0R + 12, 0x0000_0005),
            (TI0R, (0x1234_5678 << 3) | 0b101),
        ]
    );
    model.run_bus();
    assert_eq!(
        model.bus,
        vec![BusFrame::extended(0x1234_5678, &[1, 2, 3, 4, 5])]
    );
}

/// Transmit refuses while the controller is off the bus, and writes nothing.
///
/// @relation(SPH-DRV-STM32L4-016, SPH-DRV-STM32L4-021, scope=function, role=Verifies)
#[test]
fn transmit_refuses_while_the_controller_is_off_the_bus() {
    let (mut model, bxcan) = started();
    model.master_reset();
    model.accesses.clear();
    assert_eq!(
        bxcan.transmit(&mut model, &frame(1, &[])),
        Err(Error::Offline)
    );
    assert!(model.writes().is_empty());
}

/// A mailbox number of 3 from CAN_TSR.CODE is a controller fault, and nothing is written.
///
/// @relation(SPH-DRV-STM32L4-016, SPH-DRV-STM32L4-001, scope=function, role=Verifies)
#[test]
fn transmit_refuses_a_mailbox_number_that_does_not_exist() {
    let (mut model, bxcan) = started();
    model.stuck.insert(TSR, (0, 0b11 << 24));
    assert_eq!(
        bxcan.transmit(&mut model, &frame(1, &[])),
        Err(Error::Controller)
    );
    assert!(model.writes().is_empty());
}

/// Frames come out of FIFO 0 in the order of reception, each with its release, and the FIFO is
/// then empty.
///
/// @relation(SPH-DRV-STM32L4-011, SPH-DRV-STM32L4-014, scope=function, role=Verifies)
#[test]
fn receive_gives_the_frames_in_order_and_releases_each() {
    let (mut model, bxcan) = started();
    let sent = [
        BusFrame::extended(0x0A, &[1]),
        BusFrame::extended(0x0B, &[2, 3]),
        BusFrame::extended(0x0C, &[4, 5, 6, 7, 8, 9, 10, 11]),
    ];
    for one in &sent {
        assert!(model.deliver(one));
    }
    for one in &sent {
        let received = bxcan
            .receive(&mut model)
            .expect("no fault")
            .expect("a frame");
        assert_eq!(received.id(), one.id);
        assert_eq!(received.data(), one.data.as_slice());
    }
    assert_eq!(bxcan.receive(&mut model), Ok(None));
    let releases = model
        .writes()
        .iter()
        .filter(|write| **write == (RF0R, RF0R_RFOM))
        .count();
    assert_eq!(releases, 3);
    assert_no_violation(&model);
}

/// The bytes after the length of a received frame are zero, whatever the mailbox holds.
///
/// @relation(SPH-DRV-STM32L4-014, scope=function, role=Verifies)
#[test]
fn receive_gives_zero_after_the_length() {
    let (mut model, bxcan) = started();
    assert!(model.deliver(&BusFrame::extended(0x0A, &[0x11, 0x22])));
    let received = bxcan
        .receive(&mut model)
        .expect("no fault")
        .expect("a frame");
    assert_eq!(received.bytes(), &[0x11, 0x22, 0, 0, 0, 0, 0, 0]);
}

/// The filter of a DroneCAN node passes the service requests to node 42, and the hardware
/// discards the requests to other nodes, the responses, the message broadcasts, the standard frames
/// and the remote frames.
///
/// @relation(SPH-DRV-STM32L4-010, SPH-DRV-STM32L4-001, scope=function, role=Verifies)
#[test]
fn the_service_request_filter_of_a_node_passes_only_its_requests() {
    let (mut model, bxcan) = started_with(Model::new(), SERVICE_REQUESTS_TO_NODE);
    let get_node_info = service_request(1, NODE_ID, 10);
    let get_set = service_request(11, NODE_ID, 1);
    let rejected = [
        BusFrame::extended(service_request(1, 125, 10), &[]),
        BusFrame::extended(service_request(1, 0, 10), &[]),
        BusFrame::extended(get_node_info & !(1 << 15), &[]),
        BusFrame::extended(message(341, 10), &[0; 7]),
        BusFrame::extended(message(1030, 1), &[0; 8]),
        BusFrame::extended(get_node_info, &[]).remote(),
        BusFrame::standard(0x7FC, &[]),
        BusFrame::standard(0x0FC, &[]),
    ];
    for one in &rejected {
        assert!(!model.deliver(one), "{one:?}");
    }
    assert!(model.deliver(&BusFrame::extended(get_node_info, &[0xC0])));
    assert!(model.deliver(&BusFrame::extended(get_set, &[1, 2, 3])));
    let first = bxcan
        .receive(&mut model)
        .expect("no fault")
        .expect("a frame");
    let second = bxcan
        .receive(&mut model)
        .expect("no fault")
        .expect("a frame");
    assert_eq!((first.id(), second.id()), (get_node_info, get_set));
    assert_eq!(bxcan.receive(&mut model), Ok(None));
    assert_eq!(model.fifo1, 0);
    assert_no_violation(&model);
}

/// The filter that passes each extended data frame still rejects standard and remote frames in
/// hardware.
///
/// @relation(SPH-DRV-STM32L4-010, scope=function, role=Verifies)
#[test]
fn the_open_filter_passes_each_extended_data_frame_and_no_standard_or_remote_frame() {
    let (mut model, _) = started();
    assert!(model.deliver(&BusFrame::extended(0, &[])));
    assert!(model.deliver(&BusFrame::extended(MAX_ID, &[1; 8])));
    assert!(!model.deliver(&BusFrame::extended(5, &[]).remote()));
    assert!(!model.deliver(&BusFrame::standard(5, &[])));
    assert!(!model.deliver(&BusFrame::standard(5, &[]).remote()));
    assert_eq!(model.fifo.len(), 2);
}

/// A standard frame or a remote frame in FIFO 0, which the filter should have rejected, is released
/// and gives a controller fault; the next frame then comes out.
///
/// @relation(SPH-DRV-STM32L4-015, SPH-DRV-STM32L4-001, scope=function, role=Verifies)
#[test]
fn a_standard_or_remote_frame_in_the_fifo_is_released_and_reported() {
    let (mut model, bxcan) = started();
    model.inject([0x123 << 21, 1, 0, 0]);
    model.inject([(0x123 << 3) | 0b110, 0, 0, 0]);
    assert!(model.deliver(&BusFrame::extended(0x55, &[9])));
    assert_eq!(bxcan.receive(&mut model), Err(Error::Controller));
    assert_eq!(bxcan.receive(&mut model), Err(Error::Controller));
    let next = bxcan
        .receive(&mut model)
        .expect("no fault")
        .expect("a frame");
    assert_eq!(next.id(), 0x55);
    assert!(model.fifo.is_empty());
}

/// A fourth frame while three wait is lost, the three oldest stay (RFLM = 1), and the next health
/// report gives the overrun once.
///
/// @relation(SPH-DRV-STM32L4-012, SPH-DRV-STM32L4-013, scope=function, role=Verifies)
#[test]
fn an_overrun_keeps_the_three_oldest_frames_and_the_report_gives_it_once() {
    let (mut model, bxcan) = started();
    for id in 1..=3 {
        assert!(model.deliver(&BusFrame::extended(id, &[])));
    }
    assert!(!model.deliver(&BusFrame::extended(4, &[])));
    let report = bxcan.health(&mut model);
    assert!(report.overrun);
    assert!(!bxcan.health(&mut model).overrun);
    let ids: Vec<u32> = (0..3)
        .map(|_| {
            bxcan
                .receive(&mut model)
                .expect("no fault")
                .expect("a frame")
                .id()
        })
        .collect();
    assert_eq!(ids, vec![1, 2, 3]);
    assert_eq!(bxcan.receive(&mut model), Ok(None));
}

/// The rate of frames that a node takes with no loss. FIFO 0 holds three frames, and the owner
/// empties it once in each period of 1 ms. An extended data frame takes 67 to 160 bit times with
/// the intermission: 67 µs to 160 µs at 1 Mbit/s.
///
/// - With the service request filter, only the requests to node 42 take a stage. A request rate of
///   three frames or fewer in each period, 3000 frames each second, gives no loss.
/// - With the open filter, each extended data frame takes a stage. A full bus of short frames gives
///   about 14 frames in each period, so FIFO 0 loses frames after the third.
///
/// @relation(SPH-DRV-STM32L4-012, SPH-DRV-STM32L4-013, scope=function, role=Verifies)
#[test]
fn a_busy_bus_overruns_the_open_filter_and_not_the_service_request_filter() {
    let frames_per_period = 1_000 / 67;
    assert_eq!(frames_per_period, 14);
    let traffic = |index: u32| -> BusFrame {
        if index.is_multiple_of(5) {
            return BusFrame::extended(service_request(11, NODE_ID, 1), &[index as u8]);
        }
        BusFrame::extended(message(1030, 1 + index % 3), &[0; 8])
    };
    let run = |filter: Filter| -> (usize, bool) {
        let (mut model, bxcan) = started_with(Model::new(), filter);
        let mut received = 0;
        let mut overrun = false;
        for period in 0..10 {
            for index in 0..frames_per_period {
                model.deliver(&traffic(period * frames_per_period + index));
            }
            while let Ok(Some(_)) = bxcan.receive(&mut model) {
                received += 1;
            }
            overrun |= bxcan.health(&mut model).overrun;
        }
        (received, overrun)
    };
    let (requests, requests_overrun) = run(SERVICE_REQUESTS_TO_NODE);
    assert_eq!(requests, 28);
    assert!(!requests_overrun);
    let (all, all_overrun) = run(Filter::ALL);
    assert_eq!(all, 30);
    assert!(all_overrun);
}

/// The health report gives the counters, the state flags, the last error code and the mode, and
/// sets the last error code to 7 so that the next report shows only new events.
///
/// @relation(SPH-DRV-STM32L4-018, scope=function, role=Verifies)
#[test]
fn health_gives_the_counters_the_flags_and_the_last_error_once() {
    let (mut model, bxcan) = started();
    model.tec = 130;
    model.rec = 97;
    model.lec = 3;
    let report = bxcan.health(&mut model);
    assert_eq!(
        report,
        Health {
            transmit_errors: 130,
            receive_errors: 97,
            warning: true,
            passive: true,
            bus_off: false,
            last_error: 3,
            overrun: false,
            offline: false,
        }
    );
    assert!(model.writes().contains(&(ESR, ESR_LEC_SOFTWARE)));
    assert_eq!(bxcan.health(&mut model).last_error, 7);
    model.lec = 0;
    assert_eq!(bxcan.health(&mut model).last_error, 0);
    assert_eq!(bxcan.health(&mut model).last_error, 7);
}

/// A bus-off shows in the report. With ABOM = 1 the controller stays in normal mode and the
/// hardware ends the bus-off state after 128 sequences of 11 recessive bits, with no call to the
/// driver. A restart is refused meanwhile, so it cannot stop the recovery.
///
/// @relation(SPH-DRV-STM32L4-020, SPH-DRV-STM32L4-001, SPH-DRV-STM32L4-018, scope=function, role=Verifies)
#[test]
fn a_bus_off_is_reported_and_the_hardware_recovers_with_no_restart() {
    let (mut model, bxcan) = started();
    model.force_bus_off();
    let report = bxcan.health(&mut model);
    assert!(report.bus_off && report.passive && report.warning);
    assert_eq!(report.transmit_errors, 0);
    assert!(!report.offline);
    assert!(bxcan.is_normal(&mut model));
    bxcan
        .transmit(&mut model, &frame(7, &[]))
        .expect("a mailbox is empty");
    model.run_bus();
    assert!(model.bus.is_empty());
    assert_eq!(bxcan.recover(&mut model), Err(Error::OnBus));
    model.recessive_sequences(127);
    assert!(bxcan.health(&mut model).bus_off);
    model.recessive_sequences(1);
    let report = bxcan.health(&mut model);
    assert!(!report.bus_off && !report.passive);
    model.run_bus();
    assert_eq!(model.bus, vec![BusFrame::extended(7, &[])]);
    assert_no_violation(&model);
}

/// After a software master reset the controller is off the bus in Sleep mode with the reset
/// options. A restart puts the configuration back and the controller on the bus.
///
/// @relation(SPH-DRV-STM32L4-019, SPH-DRV-STM32L4-021, scope=function, role=Verifies)
#[test]
fn recover_puts_a_controller_that_is_off_the_bus_back_with_the_configuration() {
    let (mut model, bxcan) = started();
    let before = (model.mcr, model.btr, model.fa1r, model.banks[0]);
    model.master_reset();
    assert!(!bxcan.is_normal(&mut model));
    assert!(bxcan.health(&mut model).offline);
    bxcan.recover(&mut model).expect("the restart succeeds");
    assert!(bxcan.is_normal(&mut model));
    assert_eq!((model.mcr, model.btr, model.fa1r, model.banks[0]), before);
    assert_no_violation(&model);
}

/// A restart that fails its read-back leaves INRQ at 1.
///
/// @relation(SPH-DRV-STM32L4-008, SPH-DRV-STM32L4-019, scope=function, role=Verifies)
#[test]
fn a_failed_restart_leaves_the_controller_off_the_bus() {
    let (mut model, bxcan) = started();
    model.master_reset();
    model.stuck.insert(F0R2, (0b10, 0));
    assert_eq!(bxcan.recover(&mut model), Err(Error::Configuration));
    assert_ne!(model.mcr & MCR_INRQ, 0);
    assert_eq!(model.mode, Mode::Initialisation);
}

/// `is_normal` is false until INAK and SLAK both read 0, so the owner can drive the silent pin of
/// the transceiver low only after the controller left initialisation mode.
///
/// @relation(SPH-DRV-STM32L4-021, scope=function, role=Verifies)
#[test]
fn is_normal_is_true_only_when_inak_and_slak_are_clear() {
    let (mut model, bxcan) = started();
    assert!(bxcan.is_normal(&mut model));
    model.mcr |= MCR_INRQ;
    model.mode = Mode::Initialisation;
    assert!(!bxcan.is_normal(&mut model));
    model.mcr |= MCR_SLEEP;
    model.mode = Mode::Sleep;
    assert!(!bxcan.is_normal(&mut model));
    // INRQ cleared: INAK stays 1 until the controller has seen 11 recessive bits.
    model.mcr = MCR_OPTIONS | MCR_INRQ;
    model.mode = Mode::Initialisation;
    model.bus_idle = false;
    model.mcr = MCR_OPTIONS;
    assert!(!bxcan.is_normal(&mut model));
    model.bus_idle = true;
    while !bxcan.is_normal(&mut model) {}
    assert_eq!(model.mode, Mode::Normal);
}

/// A simple generator of register values for the fuzz test, with a fixed seed so that a failure
/// repeats.
struct Generator(u64);

impl Generator {
    fn next(&mut self) -> u32 {
        // The constants of the 64-bit linear congruential generator of Knuth (MMIX).
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 32) as u32
    }
}

/// A register file of random values: each read gives the next value of the generator.
struct Random(Generator);

impl Registers for Random {
    fn read(&mut self, _offset: u32) -> u32 {
        self.0.next()
    }

    fn write(&mut self, _offset: u32, _value: u32) {}
}

/// The receive path, the health report, the transmit path and the restart never panic, for any
/// register value, and each frame that receive gives holds at most eight bytes, an identifier of 29
/// bits and zero after its length.
///
/// @relation(SPH-DRV-STM32L4-001, SPH-DRV-STM32L4-014, SPH-DRV-STM32L4-007, scope=function, role=Verifies)
#[test]
fn random_register_values_never_panic_and_give_only_valid_frames() {
    let (_, bxcan) = started();
    let mut registers = Random(Generator(0x5EED_CA11));
    for _ in 0..200_000 {
        if let Ok(Some(received)) = bxcan.receive(&mut registers) {
            assert!(received.id() <= MAX_ID);
            assert!(received.data().len() <= MAX_DATA);
            let after = &received.bytes()[received.data().len()..];
            assert!(after.iter().all(|byte| *byte == 0));
        }
        let report = bxcan.health(&mut registers);
        assert!(report.last_error <= 7);
        let _ = bxcan.transmit(&mut registers, &frame(1, &[1]));
        let _ = bxcan.is_normal(&mut registers);
    }
    for _ in 0..20 {
        let _ = bxcan.recover(&mut registers);
    }
}

/// The bit times of an extended data frame with `bytes` data bytes and the intermission, with no
/// stuff bit: 64 + 8 × N bits (RM0394, figure 496, page 1516) and 3 bits of intermission.
fn frame_bits(bytes: u32) -> u32 {
    64 + 8 * bytes + 3
}

/// Runs a back-to-back burst of request frames to node 42 through the model, with the owner
/// polling each `period_us` from `phase_us`, at 1 Mbit/s. Gives the number of frames received and
/// whether FIFO 0 overran.
fn run_burst(lengths: &[u32], period_us: u32, phase_us: u32) -> (usize, bool) {
    let (mut model, bxcan) = started_with(Model::new(), SERVICE_REQUESTS_TO_NODE);
    let id = service_request(11, NODE_ID, 1);
    let mut received = 0;
    let mut poll = phase_us;
    let mut stored_at = 0;
    for bytes in lengths {
        stored_at += frame_bits(*bytes);
        while poll < stored_at {
            received += drain(&mut model, &bxcan);
            poll += period_us;
        }
        let data = vec![0; usize::try_from(*bytes).expect("fits")];
        model.deliver(&BusFrame::extended(id, &data));
    }
    received += drain(&mut model, &bxcan);
    (received, bxcan.health(&mut model).overrun)
}

/// Receives each frame of FIFO 0, and gives the number.
fn drain(model: &mut Model, bxcan: &Bxcan) -> usize {
    let mut count = 0;
    while let Ok(Some(_)) = bxcan.receive(model) {
        count += 1;
    }
    count
}

/// A multi-frame DroneCAN request of four frames has three frames of eight bytes and a shorter last
/// one. When the requester sends them back to back at 1 Mbit/s, the fourth frame comes 131 + 131 +
/// 75 = 337 µs after the end of the first at the earliest. With a poll period of 1 ms and no poll
/// in that window, the fourth frame finds three frames in FIFO 0 and is lost, even with the filter
/// of a node. A poll period of 337 µs or less receives each frame at each phase.
///
/// @relation(SPH-DRV-STM32L4-012, SPH-DRV-STM32L4-013, scope=function, role=Verifies)
#[test]
fn a_back_to_back_request_of_four_frames_needs_a_poll_period_of_337_us_or_less() {
    let request = [8, 8, 8, 1];
    let window = frame_bits(8) * 2 + frame_bits(1);
    assert_eq!(window, 337);
    // The last poll comes just before the first frame, and the next after the fourth.
    assert_eq!(run_burst(&request, 1_000, 0), (3, true));
    // A poll inside the window saves the request.
    assert_eq!(run_burst(&request, 1_000, 300), (4, false));
    for phase in 0..window {
        assert_eq!(run_burst(&request, window, phase), (4, false), "{phase}");
    }
    // A long transfer of 29 frames also needs no more.
    let mut long = vec![8; 28];
    long.push(1);
    for phase in (0..window).step_by(7) {
        assert_eq!(run_burst(&long, window, phase), (29, false), "{phase}");
    }
}

/// The shortest DroneCAN frame holds one byte, the tail byte, and takes 75 bit times with the
/// intermission. Four such requests to a node back to back, from different requesters, put the
/// fourth frame 225 µs after the first. A poll period of 225 µs receives each frame at each phase,
/// and a longer period loses the fourth frame at some phase.
///
/// @relation(SPH-DRV-STM32L4-012, SPH-DRV-STM32L4-013, scope=function, role=Verifies)
#[test]
fn back_to_back_single_byte_requests_need_a_poll_period_of_225_us_or_less() {
    let requests = [1, 1, 1, 1];
    let window = frame_bits(1) * 3;
    assert_eq!(window, 225);
    for phase in 0..window {
        assert_eq!(run_burst(&requests, window, phase), (4, false), "{phase}");
    }
    let longer = window + 1;
    let lost = (0..longer).any(|phase| run_burst(&requests, longer, phase) == (3, true));
    assert!(lost);
}

/// With `wake_on_receive`, the start enables FMPIE0 and no other interrupt source, and reads it
/// back; without it, CAN_IER stays 0.
///
/// @relation(SPH-DRV-STM32L4-022, scope=function, role=Verifies)
#[test]
fn wake_on_receive_enables_only_fmpie0() {
    let mut model = Model::new();
    let wake = Config {
        timing: timing(),
        filter: Filter::ALL,
        wake_on_receive: true,
    };
    Bxcan::start(&mut model, &wake).expect("the controller starts");
    assert_eq!(model.read(IER), IER_FMPIE0);
    let (mut model, _) = started_with(Model::new(), Filter::ALL);
    assert_eq!(model.read(IER), 0);
}
