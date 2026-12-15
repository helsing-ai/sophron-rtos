// @relation(SPH-DRV-STM32H7-035, SPH-PORT-030, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the start sequence of the FDCAN driver, its read-back, its bounded waits and its error
//! paths, against a model of the FDCAN block.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::integer_division,
    clippy::excessive_nesting,
    clippy::cognitive_complexity,
    missing_docs,
    reason = "test code; the model of the FDCAN block follows the flow charts of RM0433"
)]

mod model;

use hs_sophron_stm32h7_fdcan::{
    BitTiming, CCCR, CCCR_CCE, CCCR_DAR, CCCR_EFBI, CCCR_FDOE, CCCR_INIT, CCCR_MON, CCCR_TEST,
    Config, DBTP, Error, Fdcan, Filter, GFC, GFC_REJECT, Instance, MAX_FILTERS, MAX_POLLS,
    MESSAGE_RAM_WORDS, Mode, NBTP, Operation, RWD, RWD_WDC, RXF0C, RamRange, SIDFC, TEST, TXBC,
    XIDFC, max_reads, ram_offset,
};
use model::{Model, PROTECTED};

const OPEN: Filter = Filter {
    extended: false,
    id: 0,
    mask: 0,
};

pub fn timing() -> BitTiming {
    BitTiming::nominal(8_000_000, 500_000, 875).expect("500 kbit/s from 8 MHz")
}

pub fn classic(instance: Instance, ram: RamRange) -> Config {
    let mut filters = [OPEN; MAX_FILTERS];
    filters[1] = Filter {
        extended: true,
        id: 0x0100_0000,
        mask: 0x1F00_0000,
    };
    Config {
        instance,
        mode: Mode::Classic,
        nominal: timing(),
        filters,
        filter_count: 2,
        ram,
        rx_elements: 8,
        tx_elements: 4,
    }
}

pub fn low() -> RamRange {
    RamRange {
        start: 0,
        words: 128,
    }
}

/// @relation(SPH-DRV-STM32H7-039, scope=function, role=Verifies)
#[test]
fn start_writes_the_configuration_only_while_init_and_cce_read_one() {
    let mut model = Model::new();
    let fdcan = Fdcan::start(&mut model, &classic(Instance::Fdcan1, low()));
    assert!(fdcan.is_ok(), "{fdcan:?}");
    assert_eq!(model.guarded_violations, 0, "no write outside INIT and CCE");
    assert_eq!(
        model.init_violations, 0,
        "INIT read back before each change"
    );
    let writes = model.register_writes(0);
    let cccr: Vec<u32> = writes
        .iter()
        .filter(|(offset, _)| *offset == CCCR)
        .map(|(_, value)| *value)
        .collect();
    assert_eq!(cccr[0], CCCR_INIT, "INIT first");
    assert_eq!(cccr[1], CCCR_INIT | CCCR_CCE, "then CCE");
    assert_eq!(*cccr.last().unwrap() & CCCR_INIT, 0, "INIT cleared last");
    let first_protected = writes
        .iter()
        .position(|(offset, _)| PROTECTED.contains(offset))
        .unwrap();
    let cce = writes
        .iter()
        .position(|w| *w == (CCCR, CCCR_INIT | CCCR_CCE))
        .unwrap();
    assert!(cce < first_protected);
}

/// @relation(SPH-DRV-STM32H7-039, scope=function, role=Verifies)
#[test]
fn start_waits_for_init_to_cross_the_clock_domains() {
    let mut model = Model::new();
    model.controllers[0].cccr = 0;
    model.controllers[0].init_written = 0;
    model.controllers[0].init_shown = 0;
    model.init_lag = 5;
    assert!(Fdcan::start(&mut model, &classic(Instance::Fdcan1, low())).is_ok());
    assert_eq!(model.init_violations, 0);
    assert_eq!(model.controllers[0].cccr & CCCR_INIT, 0, "on the bus");
}

/// @relation(SPH-DRV-STM32H7-040, SPH-DRV-STM32H7-055, SPH-DRV-STM32H7-042, scope=function, role=Verifies)
#[test]
fn start_leaves_each_register_with_its_planned_value() {
    let mut model = Model::new();
    Fdcan::start(&mut model, &classic(Instance::Fdcan1, low())).unwrap();
    let controller = &model.controllers[0];
    assert_eq!(
        controller.registers[&NBTP],
        timing().nbtp().unwrap(),
        "NBTP"
    );
    assert_eq!(controller.registers[&RWD], RWD_WDC, "RAM watchdog on");
    assert_eq!(controller.registers[&GFC], GFC_REJECT, "reject the rest");
    assert_eq!(
        controller.registers[&SIDFC],
        1 << 16,
        "one standard filter at 0"
    );
    assert_eq!(
        controller.registers[&XIDFC],
        (1 << 16) | (1 << 2),
        "one extended at 1"
    );
    assert_eq!(
        controller.registers[&RXF0C],
        (8 << 16) | (3 << 2),
        "Rx FIFO 0 at 3"
    );
    assert_eq!(
        controller.registers[&TXBC],
        (4 << 24) | ((3 + 8 * 4) << 2),
        "Tx FIFO after it, no dedicated buffer"
    );
    assert_eq!(controller.cccr & (CCCR_TEST | CCCR_MON | CCCR_FDOE), 0);
}

/// @relation(SPH-DRV-STM32H7-048, scope=function, role=Verifies)
#[test]
fn start_never_sets_efbi_dar_or_csr() {
    let mut model = Model::new();
    let mut config = classic(Instance::Fdcan1, low());
    config.mode = Mode::Fd;
    config.rx_elements = 4;
    config.tx_elements = 2;
    Fdcan::start(&mut model, &config).unwrap();
    for (offset, value) in model.register_writes(0) {
        if offset == CCCR {
            assert_eq!(value & (CCCR_EFBI | CCCR_DAR | (1 << 4)), 0, "{value:#x}");
        }
    }
}

/// @relation(SPH-DRV-STM32H7-040, scope=function, role=Verifies)
#[test]
fn a_write_that_the_controller_drops_keeps_the_node_off_the_bus() {
    let mut model = Model::new();
    model.dropped = Some(RXF0C);
    let result = Fdcan::start(&mut model, &classic(Instance::Fdcan1, low()));
    assert_eq!(result.err(), Some(Error::Configuration));
    assert_ne!(model.controllers[0].cccr & CCCR_INIT, 0, "off the bus");
}

/// @relation(SPH-DRV-STM32H7-040, scope=function, role=Verifies)
#[test]
fn a_filter_word_that_differs_keeps_the_node_off_the_bus() {
    let mut model = Model::new();
    model.dropped = Some(TEST);
    let config = classic(Instance::Fdcan1, low());
    let fdcan = Fdcan::start(&mut model, &config).unwrap();
    model.ram[0] ^= 1;
    assert_eq!(
        fdcan.check_configuration(&mut model),
        Err(Error::Configuration)
    );
}

/// @relation(SPH-DRV-STM32H7-041, scope=function, role=Verifies)
#[test]
fn the_configuration_check_finds_a_changed_register_and_changes_nothing() {
    let mut model = Model::new();
    let fdcan = Fdcan::start(&mut model, &classic(Instance::Fdcan1, low())).unwrap();
    assert_eq!(fdcan.check_configuration(&mut model), Ok(()));
    let writes = model.writes.len();
    model.controllers[0].registers.insert(DBTP, 0);
    assert_eq!(
        fdcan.check_configuration(&mut model),
        Err(Error::Configuration)
    );
    assert_eq!(model.writes.len(), writes, "a check writes nothing");
}

/// @relation(SPH-DRV-STM32H7-051, SPH-DRV-STM32H7-053, scope=function, role=Verifies)
#[test]
fn a_controller_with_no_clock_ends_start_with_a_timeout() {
    let mut model = Model::new();
    model.controllers[0].cccr = 0;
    model.controllers[0].init_shown = 0;
    model.frozen = true;
    let result = Fdcan::start(&mut model, &classic(Instance::Fdcan1, low()));
    assert_eq!(result.err(), Some(Error::Timeout));
    assert!(model.reads <= max_reads(Operation::Start));
    assert!(
        model.reads >= u64::from(MAX_POLLS),
        "the wait ran to its bound"
    );
}

/// @relation(SPH-DRV-STM32H7-039, SPH-DRV-STM32H7-053, scope=function, role=Verifies)
#[test]
fn a_cce_that_does_not_set_ends_start_off_the_bus() {
    let mut model = Model::new();
    model.cce_stuck = true;
    let result = Fdcan::start(&mut model, &classic(Instance::Fdcan1, low()));
    assert_eq!(result.err(), Some(Error::Timeout));
    assert_eq!(model.guarded_violations, 0, "no protected write");
    let controller = &model.controllers[0];
    assert_eq!(controller.cccr & (CCCR_INIT | CCCR_CCE), CCCR_INIT);
    assert_eq!(
        model.register_writes(0).last(),
        Some(&(CCCR, CCCR_INIT)),
        "the last write takes the node off the bus"
    );
}

/// @relation(SPH-DRV-STM32H7-038, scope=function, role=Verifies)
#[test]
fn start_writes_only_inside_the_range_of_its_instance() {
    let mut model = Model::new();
    let high = RamRange {
        start: 128,
        words: 128,
    };
    Fdcan::start(&mut model, &classic(Instance::Fdcan2, high)).unwrap();
    for word in model.ram_writes() {
        assert!((128..256).contains(&word), "word {word}");
    }
    assert_eq!(model.register_writes(0), [], "FDCAN1 untouched");
    assert_eq!(
        model.controllers[1].registers[&SIDFC],
        (1 << 16) | (128 << 2)
    );
}

/// @relation(SPH-DRV-STM32H7-038, scope=function, role=Verifies)
#[test]
fn start_zeroes_the_range_before_the_filters() {
    let mut model = Model::new();
    for word in 0..128 {
        model.ram[word] = 0xDEAD_BEEF;
    }
    Fdcan::start(&mut model, &classic(Instance::Fdcan1, low())).unwrap();
    assert!(model.ram[3..128].iter().all(|word| *word == 0));
}

/// @relation(SPH-DRV-STM32H7-038, scope=function, role=Verifies)
#[test]
fn a_layout_that_does_not_fit_is_refused_with_no_register_access() {
    let mut small = classic(Instance::Fdcan1, low());
    small.ram.words = 3 + 8 * 4 + 4 * 4 - 1;
    let mut outside = classic(Instance::Fdcan1, low());
    outside.ram.start = MESSAGE_RAM_WORDS - 64;
    let mut fd = classic(Instance::Fdcan1, low());
    fd.mode = Mode::Fd;
    let mut empty = classic(Instance::Fdcan1, low());
    empty.rx_elements = 0;
    let mut wide = classic(Instance::Fdcan1, low());
    wide.tx_elements = 33;
    for config in [small, outside, fd, empty, wide] {
        let mut model = Model::new();
        assert_eq!(
            Fdcan::start(&mut model, &config).err(),
            Some(Error::Layout),
            "{config:?}"
        );
        assert_eq!(model.writes, [], "no register access");
    }
    let mut exact = classic(Instance::Fdcan1, low());
    exact.ram.words = 3 + 8 * 4 + 4 * 4;
    assert!(Fdcan::start(&mut Model::new(), &exact).is_ok());
}

/// @relation(SPH-DRV-STM32H7-037, scope=function, role=Verifies)
#[test]
fn a_bad_filter_is_refused_with_no_register_access() {
    let mut config = classic(Instance::Fdcan1, low());
    config.filters[0].id = 0x800;
    let mut model = Model::new();
    assert_eq!(Fdcan::start(&mut model, &config).err(), Some(Error::Filter));
    let mut too_many = classic(Instance::Fdcan1, low());
    too_many.filter_count = MAX_FILTERS + 1;
    assert_eq!(
        Fdcan::start(&mut model, &too_many).err(),
        Some(Error::Filter)
    );
    assert_eq!(model.writes, []);
}

/// @relation(SPH-DRV-STM32H7-052, scope=function, role=Verifies)
#[test]
fn start_reads_at_most_its_bound() {
    let mut model = Model::new();
    Fdcan::start(&mut model, &classic(Instance::Fdcan1, low())).unwrap();
    assert!(model.reads <= max_reads(Operation::Start));
    for operation in [
        Operation::Start,
        Operation::Transmit,
        Operation::Receive,
        Operation::Health,
        Operation::Recover,
        Operation::SelfTest,
        Operation::CheckConfiguration,
    ] {
        assert!(max_reads(operation) < 2_000_000, "{operation:?}");
    }
}

/// @relation(SPH-DRV-STM32H7-035, scope=function, role=Verifies)
#[test]
fn both_instances_run_from_one_register_block() {
    let mut model = Model::new();
    let one = Fdcan::start(&mut model, &classic(Instance::Fdcan1, low())).unwrap();
    let high = RamRange {
        start: 128,
        words: 128,
    };
    let two = Fdcan::start(&mut model, &classic(Instance::Fdcan2, high)).unwrap();
    assert_eq!(one.check_configuration(&mut model), Ok(()));
    assert_eq!(two.check_configuration(&mut model), Ok(()));
    assert_eq!(ram_offset(128), 0xC00 + 512);
}
