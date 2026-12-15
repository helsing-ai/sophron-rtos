// @relation(SPH-DRV-STM32H7-035, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the health read, the bus-off recovery and the loopback self-test of the FDCAN driver,
//! against a model of the FDCAN block.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::excessive_nesting,
    clippy::cognitive_complexity,
    missing_docs,
    reason = "test code; the model of the FDCAN block follows the flow charts of RM0433"
)]

mod model;

use hs_sophron_stm32h7_fdcan::{
    BitTiming, CCCR, CCCR_CCE, CCCR_INIT, CCCR_MON, CCCR_TEST, Config, Error, Fdcan, Filter, Frame,
    IR, IR_BO, IR_ERRORS, IR_WDI, Id, Instance, MAX_FILTERS, MAX_POLLS, Mode, Operation, RamRange,
    TEST, TEST_LBCK, max_reads,
};
use model::{BusFrame, Model};

const STANDARD: Filter = Filter {
    extended: false,
    id: 0x100,
    mask: 0x700,
};

fn config(mode: Mode) -> Config {
    let mut filters = [STANDARD; MAX_FILTERS];
    filters[1] = Filter {
        extended: true,
        id: 0,
        mask: 0,
    };
    Config {
        instance: Instance::Fdcan1,
        mode,
        nominal: BitTiming::nominal(8_000_000, 500_000, 875).unwrap(),
        filters,
        filter_count: 2,
        ram: RamRange {
            start: 0,
            words: 256,
        },
        rx_elements: 4,
        tx_elements: 3,
    }
}

fn started(mode: Mode) -> (Model, Fdcan) {
    let mut model = Model::new();
    let fdcan = Fdcan::start(&mut model, &config(mode)).unwrap();
    model.writes.clear();
    model.reads = 0;
    (model, fdcan)
}

fn accepted() -> Frame {
    Frame::classic(Id::standard(0x123).unwrap(), &[0xA5, 0x5A, 1, 2]).unwrap()
}

/// @relation(SPH-DRV-STM32H7-049, SPH-PORT-089, SPH-PORT-090, scope=function, role=Verifies)
#[test]
fn health_gives_the_counters_and_the_states_and_clears_the_flags_that_it_read() {
    let (mut model, fdcan) = started(Mode::Classic);
    model.controllers[0].ecr = (7 << 16) | (1 << 15) | (127 << 8) | 96;
    model.controllers[0].psr = (0b011 << 8) | (1 << 6) | (1 << 5) | 0b001;
    model.controllers[0].ir = IR_WDI | (1 << 0);
    let health = fdcan.health(&mut model);
    assert_eq!(health.transmit_errors, 96);
    assert_eq!(health.receive_errors, 127);
    assert!(health.receive_passive);
    assert_eq!(health.error_log, 7);
    assert!(health.error_passive && health.warning && !health.bus_off);
    assert_eq!((health.last_error, health.data_last_error), (1, 3));
    assert!(!health.offline);
    assert_eq!(health.flags, IR_WDI);
    assert_eq!(
        model.controllers[0].ir, 1,
        "RF0N is not an error flag; it stays"
    );
    assert_eq!(model.writes, [(IR, IR_WDI)]);
    assert!(model.reads <= max_reads(Operation::Health));
    let again = fdcan.health(&mut model);
    assert_eq!((again.error_log, again.last_error, again.flags), (0, 7, 0));
    assert_eq!(IR_ERRORS & (1 << 0), 0);
}

/// @relation(SPH-DRV-STM32H7-049, SPH-DRV-STM32H7-050, scope=function, role=Verifies)
#[test]
fn a_bus_off_shows_in_health_and_recovery_clears_init_with_the_configuration_kept() {
    let (mut model, fdcan) = started(Mode::Classic);
    model.bus_off(0);
    let health = fdcan.health(&mut model);
    assert!(health.bus_off && health.offline);
    assert_eq!(health.transmit_errors, 255);
    assert_ne!(health.flags & IR_BO, 0);
    model.writes.clear();
    model.reads = 0;
    assert_eq!(fdcan.recover(&mut model), Ok(()));
    assert_eq!(model.controllers[0].cccr & CCCR_INIT, 0, "on the bus again");
    assert!(model.reads <= max_reads(Operation::Recover));
    assert_eq!(model.guarded_violations, 0);
    assert_eq!(fdcan.check_configuration(&mut model), Ok(()));
    for (offset, _) in model.register_writes(0) {
        assert_eq!(offset, CCCR, "recovery writes only CCCR");
    }
}

/// @relation(SPH-DRV-STM32H7-050, scope=function, role=Verifies)
#[test]
fn recovery_is_refused_when_the_node_is_not_bus_off() {
    let (mut model, fdcan) = started(Mode::Classic);
    model.controllers[0].cccr |= CCCR_INIT;
    model.controllers[0].init_shown = CCCR_INIT;
    assert_eq!(fdcan.recover(&mut model), Err(Error::NotBusOff));
    assert_eq!(model.writes, [], "an INIT of the safe state stays");
    assert_ne!(model.controllers[0].cccr & CCCR_INIT, 0);
}

/// @relation(SPH-DRV-STM32H7-050, SPH-DRV-STM32H7-044, scope=function, role=Verifies)
#[test]
fn the_driver_does_not_leave_bus_off_by_itself() {
    let (mut model, fdcan) = started(Mode::Classic);
    model.bus_off(0);
    let frame = accepted();
    for _ in 0..3 {
        assert_eq!(fdcan.transmit(&mut model, &frame), Err(Error::Offline));
        let _ = fdcan.health(&mut model);
        let _ = fdcan.receive(&mut model);
        assert!(fdcan.check_configuration(&mut model).is_ok());
    }
    assert_ne!(model.controllers[0].cccr & CCCR_INIT, 0);
    for (offset, value) in model.register_writes(0) {
        assert!(offset != CCCR || value & CCCR_INIT != 0);
    }
}

/// @relation(SPH-DRV-STM32H7-051, SPH-DRV-STM32H7-053, scope=function, role=Verifies)
#[test]
fn a_recovery_that_init_does_not_follow_ends_off_the_bus_with_a_timeout() {
    let (mut model, fdcan) = started(Mode::Classic);
    model.bus_off(0);
    model.frozen = true;
    assert_eq!(fdcan.recover(&mut model), Err(Error::Timeout));
    assert!(model.reads <= max_reads(Operation::Recover));
    assert!(model.reads >= u64::from(MAX_POLLS));
}

/// @relation(SPH-DRV-STM32H7-054, SPH-PORT-088, scope=function, role=Verifies)
#[test]
fn the_self_test_loops_a_frame_back_with_the_bus_quiet_and_restores_the_configuration() {
    let (mut model, fdcan) = started(Mode::Classic);
    assert_eq!(fdcan.self_test(&mut model, &accepted()), Ok(()));
    assert_eq!(model.bus[0], [], "nothing on the bus");
    assert_eq!(model.guarded_violations, 0);
    assert_eq!(model.init_violations, 0);
    assert!(model.reads <= max_reads(Operation::SelfTest));
    let controller = &model.controllers[0];
    assert_eq!(controller.cccr & (CCCR_INIT | CCCR_TEST | CCCR_MON), 0);
    assert_eq!(controller.test, 0);
    assert_eq!(fdcan.check_configuration(&mut model), Ok(()));
    let writes = model.register_writes(0);
    let lbck = writes.iter().position(|w| *w == (TEST, TEST_LBCK)).unwrap();
    let monitored = writes
        .iter()
        .position(|(offset, value)| *offset == CCCR && value & CCCR_MON != 0)
        .unwrap();
    assert!(monitored < lbck, "MON before LBCK: no external loopback");
}

/// @relation(SPH-DRV-STM32H7-054, scope=function, role=Verifies)
#[test]
fn the_self_test_passes_an_fd_frame_of_64_bytes_with_a_switched_data_phase() {
    let data_phase = BitTiming::data(8_000_000, 2_000_000, 750).unwrap();
    let (mut model, fdcan) = started(Mode::FdSwitched(data_phase));
    let data: Vec<u8> = (0..64).map(|byte| byte ^ 0x3C).collect();
    let frame = Frame::fd(Id::extended(0x1ABC_0001).unwrap(), true, &data).unwrap();
    assert_eq!(fdcan.self_test(&mut model, &frame), Ok(()));
}

/// @relation(SPH-DRV-STM32H7-054, SPH-DRV-STM32H7-042, scope=function, role=Verifies)
#[test]
fn a_frame_that_no_filter_accepts_does_not_come_back() {
    let (mut model, fdcan) = started(Mode::Classic);
    let rejected = Frame::classic(Id::standard(0x200).unwrap(), &[1]).unwrap();
    assert_eq!(
        fdcan.self_test(&mut model, &rejected),
        Err(Error::LoopbackMissing)
    );
    assert_eq!(
        model.controllers[0].cccr & CCCR_INIT,
        0,
        "configuration back"
    );
    assert_eq!(fdcan.check_configuration(&mut model), Ok(()));
    assert!(model.reads <= max_reads(Operation::SelfTest));
}

/// @relation(SPH-DRV-STM32H7-054, scope=function, role=Verifies)
#[test]
fn a_lost_or_changed_frame_is_its_own_result() {
    let (mut model, fdcan) = started(Mode::Classic);
    model.loopback_lost = true;
    assert_eq!(
        fdcan.self_test(&mut model, &accepted()),
        Err(Error::LoopbackMissing)
    );
    model.loopback_lost = false;
    model.loopback_flips = true;
    assert_eq!(
        fdcan.self_test(&mut model, &accepted()),
        Err(Error::LoopbackDiffers)
    );
    assert_eq!(fdcan.check_configuration(&mut model), Ok(()));
}

/// @relation(SPH-DRV-STM32H7-054, SPH-DRV-STM32H7-053, scope=function, role=Verifies)
#[test]
fn a_loopback_mode_that_does_not_set_sends_nothing_and_ends_on_the_bus() {
    let (mut model, fdcan) = started(Mode::Classic);
    model.dropped = Some(TEST);
    assert_eq!(
        fdcan.self_test(&mut model, &accepted()),
        Err(Error::Configuration)
    );
    assert_eq!(model.bus[0], [], "no frame on the bus without the loopback");
    assert_eq!(fdcan.check_configuration(&mut model), Ok(()));
}

/// @relation(SPH-DRV-STM32H7-054, SPH-DRV-STM32H7-053, scope=function, role=Verifies)
#[test]
fn a_self_test_whose_restore_fails_leaves_the_node_off_the_bus() {
    let (mut model, fdcan) = started(Mode::Classic);
    model.cce_stuck = true;
    assert_eq!(
        fdcan.self_test(&mut model, &accepted()),
        Err(Error::Timeout)
    );
    let controller = &model.controllers[0];
    assert_eq!(
        controller.cccr & (CCCR_INIT | CCCR_CCE | CCCR_TEST | CCCR_MON),
        CCCR_INIT
    );
    assert!(model.reads <= max_reads(Operation::SelfTest));
}

/// @relation(SPH-DRV-STM32H7-054, scope=function, role=Verifies)
#[test]
fn the_self_test_discards_pending_frames_and_the_node_works_after_it() {
    let (mut model, fdcan) = started(Mode::Classic);
    model.deliver(0, &BusFrame::standard(0x100, &[7]));
    assert_eq!(fdcan.self_test(&mut model, &accepted()), Ok(()));
    assert_eq!(fdcan.receive(&mut model), Ok(None), "CCE reset Rx FIFO 0");
    model.deliver(0, &BusFrame::standard(0x101, &[8]));
    assert_eq!(fdcan.receive(&mut model).unwrap().unwrap().data(), [8]);
    fdcan.transmit(&mut model, &accepted()).unwrap();
    assert_eq!(model.bus[0].len(), 1);
}
