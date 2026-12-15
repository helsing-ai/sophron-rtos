// @relation(SPH-DRV-STM32H7-035, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the transmission, the reception and the filters of the FDCAN driver through the message
//! RAM of a model of the FDCAN block.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::excessive_nesting,
    clippy::cognitive_complexity,
    missing_docs,
    reason = "test code; the model of the FDCAN block follows the flow charts of RM0433"
)]

mod model;

use hs_sophron_stm32h7_fdcan::{
    BitTiming, CCCR_INIT, Config, Error, Fdcan, Filter, Frame, Id, Instance, MAX_FILTERS, Mode,
    Operation, RXF0A, RamRange, code_of, length_of, max_reads,
};
use model::{BusFrame, Model};

const NONE: Filter = Filter {
    extended: false,
    id: 0,
    mask: 0x7FF,
};

fn config(mode: Mode, filters: &[Filter]) -> Config {
    let mut list = [NONE; MAX_FILTERS];
    list[..filters.len()].copy_from_slice(filters);
    Config {
        instance: Instance::Fdcan1,
        mode,
        nominal: BitTiming::nominal(8_000_000, 500_000, 875).unwrap(),
        filters: list,
        filter_count: filters.len(),
        ram: RamRange {
            start: 0,
            words: 256,
        },
        rx_elements: 4,
        tx_elements: 3,
    }
}

fn accept_all() -> [Filter; 2] {
    [
        Filter {
            extended: false,
            id: 0,
            mask: 0,
        },
        Filter {
            extended: true,
            id: 0,
            mask: 0,
        },
    ]
}

fn started(mode: Mode, filters: &[Filter]) -> (Model, Fdcan) {
    let mut model = Model::new();
    let fdcan = Fdcan::start(&mut model, &config(mode, filters)).unwrap();
    (model, fdcan)
}

/// @relation(SPH-DRV-STM32H7-035, SPH-DRV-STM32H7-043, scope=function, role=Verifies)
#[test]
fn a_classic_frame_goes_out_through_the_tx_fifo() {
    let (mut model, fdcan) = started(Mode::Classic, &accept_all());
    let frame = Frame::classic(Id::extended(0x1000_0123).unwrap(), &[1, 2, 3, 4, 5]).unwrap();
    fdcan.transmit(&mut model, &frame).unwrap();
    assert_eq!(
        model.bus[0],
        [BusFrame::extended(0x1000_0123, &[1, 2, 3, 4, 5])]
    );
    let standard = Frame::classic(Id::standard(0x7FF).unwrap(), &[]).unwrap();
    fdcan.transmit(&mut model, &standard).unwrap();
    assert_eq!(model.bus[0][1], BusFrame::standard(0x7FF, &[]));
}

/// @relation(SPH-DRV-STM32H7-043, scope=function, role=Verifies)
#[test]
fn frames_go_out_in_the_order_written() {
    let (mut model, fdcan) = started(Mode::Classic, &accept_all());
    for byte in 0..7_u8 {
        let frame = Frame::classic(Id::extended(0x0100).unwrap(), &[byte]).unwrap();
        fdcan.transmit(&mut model, &frame).unwrap();
    }
    let order: Vec<u8> = model.bus[0].iter().map(|frame| frame.data[0]).collect();
    assert_eq!(
        order,
        [0, 1, 2, 3, 4, 5, 6],
        "across the wrap of the put index"
    );
}

/// @relation(SPH-DRV-STM32H7-043, scope=function, role=Verifies)
#[test]
fn a_full_tx_fifo_refuses_the_frame_with_no_message_ram_write() {
    let (mut model, fdcan) = started(Mode::Classic, &accept_all());
    model.no_ack = true;
    let frame = Frame::classic(Id::standard(1).unwrap(), &[9]).unwrap();
    for _ in 0..3 {
        fdcan.transmit(&mut model, &frame).unwrap();
    }
    let writes = model.writes.len();
    assert_eq!(fdcan.transmit(&mut model, &frame), Err(Error::Full));
    assert_eq!(model.writes.len(), writes);
}

/// @relation(SPH-DRV-STM32H7-044, scope=function, role=Verifies)
#[test]
fn a_node_off_the_bus_refuses_the_frame_with_no_message_ram_write() {
    let (mut model, fdcan) = started(Mode::Classic, &accept_all());
    model.bus_off(0);
    let writes = model.writes.len();
    let frame = Frame::classic(Id::standard(1).unwrap(), &[9]).unwrap();
    assert_eq!(fdcan.transmit(&mut model, &frame), Err(Error::Offline));
    assert_eq!(model.writes.len(), writes);
    assert!(model.reads > 0);
    assert_ne!(model.controllers[0].cccr & CCCR_INIT, 0);
}

/// @relation(SPH-DRV-STM32H7-045, SPH-DRV-STM32H7-047, scope=function, role=Verifies)
#[test]
fn a_received_frame_is_read_at_the_get_index_and_acknowledged() {
    let (mut model, fdcan) = started(Mode::Classic, &accept_all());
    assert_eq!(fdcan.receive(&mut model), Ok(None), "an empty FIFO");
    for value in 0..6_u8 {
        model.deliver(0, &BusFrame::standard(0x123, &[value, 0xAA]));
        let frame = fdcan.receive(&mut model).unwrap().unwrap();
        assert_eq!(frame.id(), Id::standard(0x123).unwrap());
        assert_eq!(frame.data(), [value, 0xAA]);
        assert!(frame.bytes()[2..].iter().all(|byte| *byte == 0));
        let get = u32::from(value) % 4;
        assert_eq!(model.writes.last(), Some(&(RXF0A, get)));
    }
    assert!(model.reads <= max_reads(Operation::Receive) * 20);
}

/// @relation(SPH-DRV-STM32H7-047, scope=function, role=Verifies)
#[test]
fn bytes_of_an_earlier_frame_in_the_element_do_not_reach_the_caller() {
    let (mut model, fdcan) = started(Mode::Classic, &accept_all());
    model.deliver(0, &BusFrame::standard(1, &[1, 2, 3, 4, 5, 6, 7, 8]));
    let _ = fdcan.receive(&mut model).unwrap();
    for _ in 0..3 {
        model.deliver(0, &BusFrame::standard(1, &[9]));
        let _ = fdcan.receive(&mut model).unwrap();
    }
    model.deliver(0, &BusFrame::standard(2, &[0x55]));
    let frame = fdcan.receive(&mut model).unwrap().unwrap();
    assert_eq!(frame.data(), [0x55]);
    assert_eq!(frame.bytes()[1..], [0; 63], "the element held 2..8 before");
}

/// A classic instance refuses an element that marks a CAN FD frame of 64 bytes: it reads RXF0S and
/// the two header words of the element, acknowledges the element, and gives no frame. The next frame
/// of the FIFO then reads.
/// @relation(SPH-DRV-STM32H7-056, scope=function, role=Verifies)
#[test]
fn a_can_fd_element_on_a_classic_instance_is_refused_and_acknowledged() {
    let (mut model, fdcan) = started(Mode::Classic, &accept_all());
    let fd = BusFrame {
        fd: true,
        ..BusFrame::standard(0x123, &[0x5A; 64])
    };
    model.deliver(0, &fd);
    model.deliver(0, &BusFrame::standard(0x124, &[7]));
    let reads = model.reads;
    assert_eq!(fdcan.receive(&mut model), Err(Error::Controller));
    assert_eq!(model.reads, reads + 3, "RXF0S and the two header words");
    assert_eq!(model.writes.last(), Some(&(RXF0A, 0)), "acknowledged");
    let next = fdcan.receive(&mut model).unwrap().unwrap();
    assert_eq!(next.id(), Id::standard(0x124).unwrap());
    assert_eq!(next.data(), [7]);
}

/// @relation(SPH-DRV-STM32H7-045, scope=function, role=Verifies)
#[test]
fn a_get_index_outside_the_fifo_is_refused_with_no_message_ram_read() {
    let (mut model, fdcan) = started(Mode::Classic, &accept_all());
    model.deliver(0, &BusFrame::standard(1, &[1]));
    model.forced_get = Some(4);
    let reads = model.reads;
    let writes = model.writes.len();
    assert_eq!(fdcan.receive(&mut model), Err(Error::Controller));
    assert_eq!(model.reads, reads + 1, "only RXF0S");
    assert_eq!(model.writes.len(), writes, "no acknowledge");
}

/// @relation(SPH-DRV-STM32H7-046, scope=function, role=Verifies)
#[test]
fn a_length_that_the_format_cannot_hold_is_refused() {
    let id = Id::standard(5).unwrap();
    assert!(Frame::classic(id, &[0; 9]).is_none());
    assert!(Frame::fd(id, false, &[0; 9]).is_none());
    assert!(Frame::fd(id, false, &[0; 65]).is_none());
    for length in [0, 8, 12, 16, 20, 24, 32, 48, 64] {
        assert!(Frame::fd(id, true, &vec![0; length]).is_some(), "{length}");
        let code = code_of(u8::try_from(length).unwrap()).unwrap();
        assert_eq!(usize::from(length_of(code, true)), length);
    }
    assert_eq!(length_of(15, false), 8, "a classic DLC above 8 is 8 bytes");
    assert!(Id::standard(0x800).is_none());
    assert!(Id::extended(0x2000_0000).is_none());
}

/// @relation(SPH-DRV-STM32H7-046, scope=function, role=Verifies)
#[test]
fn an_fd_frame_on_a_classic_instance_is_refused_with_no_write() {
    let (mut model, fdcan) = started(Mode::Classic, &accept_all());
    let writes = model.writes.len();
    let frame = Frame::fd(Id::standard(5).unwrap(), false, &[1]).unwrap();
    assert_eq!(fdcan.transmit(&mut model, &frame), Err(Error::Format));
    let (mut fd_model, fd) = started(Mode::Fd, &accept_all());
    let switched = Frame::fd(Id::standard(5).unwrap(), true, &[1]).unwrap();
    assert_eq!(fd.transmit(&mut fd_model, &switched), Err(Error::Format));
    assert_eq!(model.writes.len(), writes);
}

/// @relation(SPH-DRV-STM32H7-035, SPH-DRV-STM32H7-046, scope=function, role=Verifies)
#[test]
fn an_fd_frame_of_64_bytes_with_a_switched_data_phase_goes_through_the_message_ram() {
    let data_phase = BitTiming::data(8_000_000, 2_000_000, 750).unwrap();
    let (mut model, fdcan) = started(Mode::FdSwitched(data_phase), &accept_all());
    let data: Vec<u8> = (0..64).collect();
    let frame = Frame::fd(Id::extended(0x0ABC_DEF0).unwrap(), true, &data).unwrap();
    fdcan.transmit(&mut model, &frame).unwrap();
    let sent = model.bus[0][0].clone();
    assert!(sent.fd && sent.switched);
    assert_eq!(sent.data, data);
    model.deliver(0, &sent);
    let received = fdcan.receive(&mut model).unwrap().unwrap();
    assert_eq!(received, frame);
}

/// @relation(SPH-DRV-STM32H7-042, scope=function, role=Verifies)
#[test]
fn only_frames_that_match_a_filter_are_stored() {
    let filters = [
        Filter {
            extended: false,
            id: 0x120,
            mask: 0x7F0,
        },
        Filter {
            extended: true,
            id: 0x0000_1000,
            mask: 0x0000_FF00,
        },
    ];
    let (mut model, fdcan) = started(Mode::Classic, &filters);
    model.deliver(0, &BusFrame::standard(0x12F, &[1]));
    model.deliver(0, &BusFrame::standard(0x130, &[2]));
    model.deliver(0, &BusFrame::extended(0x1FFF_10AB, &[3]));
    model.deliver(0, &BusFrame::extended(0x0000_2000, &[4]));
    model.deliver(0, &BusFrame::extended(0x120, &[5]));
    let mut got = Vec::new();
    while let Some(frame) = fdcan.receive(&mut model).unwrap() {
        got.push(frame.data()[0]);
    }
    assert_eq!(
        got,
        [1, 3],
        "a standard filter does not match an extended frame"
    );
}

/// @relation(SPH-DRV-STM32H7-042, scope=function, role=Verifies)
#[test]
fn an_empty_filter_list_rejects_each_frame_and_each_remote_frame_is_rejected() {
    let (mut model, fdcan) = started(Mode::Classic, &[]);
    model.deliver(0, &BusFrame::standard(1, &[1]));
    model.deliver(0, &BusFrame::extended(1, &[1]));
    assert_eq!(fdcan.receive(&mut model), Ok(None));
    let (mut open, any) = started(Mode::Classic, &accept_all());
    let mut remote = BusFrame::standard(1, &[]);
    remote.remote = true;
    open.deliver(0, &remote);
    assert_eq!(any.receive(&mut open), Ok(None));
}

/// @relation(SPH-DRV-STM32H7-042, scope=function, role=Verifies)
#[test]
fn a_filter_out_of_the_range_of_its_kind_has_no_element() {
    let standard = Filter {
        extended: false,
        id: 0x7FF,
        mask: 0x7FF,
    };
    assert_eq!(
        standard.element(),
        Some([(0b10 << 30) | (0b001 << 27) | (0x7FF << 16) | 0x7FF, 0])
    );
    assert!(
        Filter {
            mask: 0x800,
            ..standard
        }
        .element()
        .is_none()
    );
    let extended = Filter {
        extended: true,
        id: 0x1FFF_FFFF,
        mask: 0,
    };
    assert_eq!(
        extended.element(),
        Some([(0b001 << 29) | 0x1FFF_FFFF, 0b10 << 30])
    );
}
