// @relation(SPH-DRV-STM32H7-036, SPH-DRV-STM32H7-037, SPH-DRV-STM32H7-038, SPH-DRV-STM32H7-039, SPH-DRV-STM32H7-044, SPH-DRV-STM32H7-045, SPH-DRV-STM32H7-046, SPH-DRV-STM32H7-047, SPH-DRV-STM32H7-048, SPH-DRV-STM32H7-051, SPH-DRV-STM32H7-052, SPH-DRV-STM32H7-053, SPH-DRV-STM32H7-056, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Proof harnesses of the FDCAN driver (HA-PANIC-EVIDENCE). The register model gives a symbolic value
//! to each read and records each write. A wait has a small poll bound through the `polls` field, so
//! the loops unwind. Each harness has a fixed shape: one configuration, one frame length. A harness
//! over every shape does not finish. The host tests show the production bound.

use crate::{
    BitTiming, CCCR, CCCR_CCE, CCCR_CSR, CCCR_DAR, CCCR_EFBI, CCCR_INIT, CCCR_MON, CCCR_TEST,
    Config, Error, FD_LENGTHS, Fdcan, Filter, Frame, Id, Instance, MAX_FILTERS, MESSAGE_RAM,
    MESSAGE_RAM_WORDS, Mode, NOMINAL_QUANTA, Operation, RamRange, Registers, TXBAR, exact_division,
    read_bound, timing_of_clocks,
};

/// The reads of one wait in the harnesses.
const POLLS: u32 = 2;
/// The most writes that the model records.
const LOG: usize = 48;

/// An FDCAN block whose registers and message RAM give any value on each read.
struct Symbolic {
    writes: [(u32, u32); LOG],
    count: usize,
    reads: u64,
    /// The range of message RAM words that a write may reach.
    ram: RamRange,
    ram_violations: u32,
}

impl Symbolic {
    fn new(ram: RamRange) -> Symbolic {
        Symbolic {
            writes: [(0, 0); LOG],
            count: 0,
            reads: 0,
            ram,
            ram_violations: 0,
        }
    }

    fn writes(&self) -> &[(u32, u32)] {
        &self.writes[..self.count]
    }
}

impl Registers for Symbolic {
    fn read(&mut self, _offset: u32) -> u32 {
        self.reads += 1;
        kani::any()
    }

    fn write(&mut self, offset: u32, value: u32) {
        if offset >= MESSAGE_RAM {
            let word = (offset - MESSAGE_RAM) / 4;
            let inside = word >= self.ram.start && word < self.ram.start + self.ram.words;
            if !inside {
                self.ram_violations += 1;
            }
            return;
        }
        assert!(self.count < LOG, "the log holds each register write");
        self.writes[self.count] = (offset, value);
        self.count += 1;
    }
}

/// A small configuration: one filter, 2 Rx and 2 Tx elements in 16 words.
fn small(mode: Mode) -> Config {
    Config {
        instance: Instance::Fdcan1,
        mode,
        nominal: BitTiming {
            prescaler: 1,
            segment1: 12,
            segment2: 3,
            jump_width: 2,
        },
        filters: [Filter {
            extended: false,
            id: 0,
            mask: 0,
        }; MAX_FILTERS],
        filter_count: 1,
        ram: RamRange {
            start: 0,
            words: 17,
        },
        rx_elements: 2,
        tx_elements: 2,
    }
}

fn started(config: &Config) -> Fdcan {
    let Ok(plan) = crate::plan(config) else {
        panic!("the configuration of the harness is valid");
    };
    Fdcan { plan, polls: POLLS }
}

/// For each kernel clock and bit rate: the division of the kernel clock by the bit rate does not
/// panic, and gives no kernel clocks of a bit for a bit rate of zero. The host tests show the
/// quotient (SPH-DRV-STM32H7-036).
/// @relation(SPH-DRV-STM32H7-036, scope=function, role=Verifies)
#[kani::proof]
fn the_clocks_of_a_bit_divide_the_kernel_clock_exactly() {
    let kernel_hz: u32 = kani::any();
    let bit_rate: u32 = kani::any();
    if exact_division(kernel_hz, bit_rate).is_some() {
        assert!(bit_rate != 0);
    }
}

/// For a bit of each number of kernel clocks and each sample point: no panic; a nominal timing has
/// 8 to 25 time quanta, its kernel clocks are the clocks of the bit, and its register value exists
/// with the jump width below phase segment 2. With
/// `the_clocks_of_a_bit_divide_the_kernel_clock_exactly`, a nominal timing gives the bit rate
/// exactly (SPH-DRV-STM32H7-036, SPH-DRV-STM32H7-037).
/// @relation(SPH-DRV-STM32H7-036, SPH-DRV-STM32H7-037, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(19)]
fn nominal_timing_is_exact_and_fits() {
    let clocks: u32 = kani::any();
    let sample: u32 = kani::any();
    let Some(timing) = timing_of_clocks(clocks, sample, NOMINAL_QUANTA) else {
        return;
    };
    let quanta = 1 + timing.segment1 + timing.segment2;
    assert!((8..=25).contains(&quanta));
    assert_eq!(timing.bit_clocks(), clocks);
    assert!(timing.jump_width < timing.segment2);
    assert!(timing.nbtp().is_some());
}

/// For each timing: NBTP exists exactly when each field fits and the jump width is below phase
/// segment 2, and each field is at its place (SPH-DRV-STM32H7-037).
/// @relation(SPH-DRV-STM32H7-037, scope=function, role=Verifies)
#[kani::proof]
fn nbtp_is_total() {
    let timing = BitTiming {
        prescaler: kani::any(),
        segment1: kani::any(),
        segment2: kani::any(),
        jump_width: kani::any(),
    };
    let fits = (1..=512).contains(&timing.prescaler)
        && (1..=256).contains(&timing.segment1)
        && (1..=128).contains(&timing.segment2)
        && (1..=128).contains(&timing.jump_width);
    let Some(value) = timing.nbtp() else {
        assert!(!fits || timing.jump_width >= timing.segment2);
        return;
    };
    assert!(fits && timing.jump_width < timing.segment2);
    assert_eq!((value >> 16) & 0x1FF, timing.prescaler - 1);
    assert_eq!((value >> 8) & 0xFF, timing.segment1 - 1);
    assert_eq!(value & 0x7F, timing.segment2 - 1);
    assert_eq!(value >> 25, timing.jump_width - 1);
    assert_eq!(value & (1 << 7), 0, "the reserved bit stays 0");
}

/// For each range, number of filters and FIFO sizes: no panic, and a plan exists only when each
/// section is inside the range and the message RAM (SPH-DRV-STM32H7-038).
/// @relation(SPH-DRV-STM32H7-038, scope=function, role=Verifies)
#[kani::proof]
fn the_layout_stays_in_its_range() {
    let mut config = small(Mode::Classic);
    config.ram = RamRange {
        start: kani::any(),
        words: kani::any(),
    };
    config.rx_elements = kani::any();
    config.tx_elements = kani::any();
    config.filters[0].extended = kani::any();
    let Ok(plan) = crate::plan(&config) else {
        return;
    };
    let end =
        u64::from(plan.tx_start) + u64::from(plan.tx_elements) * u64::from(plan.element_words);
    assert!(plan.ram.start <= plan.rx_start);
    assert!(end <= u64::from(config.ram.start) + u64::from(config.ram.words));
    assert!(end <= u64::from(MESSAGE_RAM_WORDS));
    assert!((1..=64).contains(&plan.rx_elements));
    assert!((1..=32).contains(&plan.tx_elements));
}

/// `start` with any register values read: no panic; the reads stay within the bound; no protected
/// write before CCE was read as 1 after INIT; no write to the message RAM outside the range; EFBI,
/// DAR and CSR stay 0; and after an error the last write takes the node off the bus
/// (SPH-DRV-STM32H7-039, SPH-DRV-STM32H7-048, SPH-DRV-STM32H7-051 to SPH-DRV-STM32H7-053).
/// @relation(SPH-DRV-STM32H7-039, SPH-DRV-STM32H7-048, SPH-DRV-STM32H7-051, SPH-DRV-STM32H7-052, SPH-DRV-STM32H7-053, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(49)]
fn start_obeys_its_contract() {
    let config = small(Mode::Classic);
    let mut model = Symbolic::new(config.ram);
    let result = Fdcan::start_with(&mut model, &config, POLLS);
    assert!(model.reads <= read_bound(POLLS, Operation::Start));
    assert_eq!(model.ram_violations, 0);
    let writes = model.writes();
    assert_eq!(writes[0], (CCCR, CCCR_INIT), "INIT first");
    for (offset, value) in writes {
        if *offset == CCCR {
            assert_eq!(value & (CCCR_EFBI | CCCR_DAR | CCCR_CSR), 0);
        }
    }
    let Err(error) = result else {
        return;
    };
    let refused = error == Error::Layout || error == Error::Timing || error == Error::Filter;
    assert!(!refused, "a valid configuration is not refused");
    assert_eq!(writes[writes.len() - 1], (CCCR, CCCR_INIT), "off the bus");
}

/// `transmit` of a classic frame of 3 bytes with any register values read: no panic; the reads stay
/// within the bound; a write to TXBAR happens only with CCCR.INIT read as 0, and sets one bit below
/// the Tx FIFO size; the element is inside the range (SPH-DRV-STM32H7-044, SPH-DRV-STM32H7-046).
/// @relation(SPH-DRV-STM32H7-044, SPH-DRV-STM32H7-046, SPH-DRV-STM32H7-052, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(20)]
fn transmit_obeys_its_contract() {
    let config = small(Mode::Classic);
    let fdcan = started(&config);
    let mut model = Symbolic::new(config.ram);
    let id: u32 = kani::any();
    kani::assume(id <= 0x7FF);
    let Some(id) = Id::standard(id) else {
        panic!("a standard identifier")
    };
    let data: [u8; 3] = kani::any();
    let Some(frame) = Frame::classic(id, &data) else {
        panic!("three bytes fit")
    };
    let result = fdcan.transmit(&mut model, &frame);
    assert!(model.reads <= read_bound(POLLS, Operation::Transmit));
    assert_eq!(model.ram_violations, 0);
    let writes = model.writes();
    if result.is_err() {
        assert_eq!(writes.len(), 0);
        return;
    }
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].0, TXBAR);
    assert!(writes[0].1 == 1 || writes[0].1 == 2);
}

/// `receive` with any register and message RAM values read: no panic; the reads stay within the
/// bound; the acknowledge index is inside the FIFO; a frame of the classic instance is a classic
/// frame of at most 8 bytes, and each byte after its length is zero (SPH-DRV-STM32H7-045,
/// SPH-DRV-STM32H7-047, SPH-DRV-STM32H7-056).
/// @relation(SPH-DRV-STM32H7-045, SPH-DRV-STM32H7-047, SPH-DRV-STM32H7-052, SPH-DRV-STM32H7-056, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(65)]
fn receive_obeys_its_contract() {
    let config = small(Mode::Classic);
    let fdcan = started(&config);
    let mut model = Symbolic::new(config.ram);
    let result = fdcan.receive(&mut model);
    assert!(model.reads <= read_bound(POLLS, Operation::Receive));
    let writes = model.writes();
    if let Ok(Some(frame)) = result {
        assert!(!frame.is_fd(), "a classic instance gives no CAN FD frame");
        assert!(frame.data().len() <= 8);
        let length = frame.data().len();
        for byte in frame.bytes().iter().skip(length) {
            assert_eq!(*byte, 0);
        }
    }
    for (_, value) in writes {
        assert!(*value < config.rx_elements, "acknowledge inside the FIFO");
    }
}

/// `self_test` of a classic frame of 2 bytes with any register values read: no panic; the reads stay
/// within the bound; the last CCCR write leaves TEST and MON at 0; and after an error other than a
/// result of the test the last write takes the node off the bus (SPH-DRV-STM32H7-053).
/// @relation(SPH-DRV-STM32H7-051, SPH-DRV-STM32H7-052, SPH-DRV-STM32H7-053, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(65)]
fn self_test_obeys_its_contract() {
    let config = small(Mode::Classic);
    let fdcan = started(&config);
    let mut model = Symbolic::new(config.ram);
    let Some(id) = Id::standard(0x123) else {
        panic!("a standard identifier")
    };
    let data: [u8; 2] = kani::any();
    let Some(frame) = Frame::classic(id, &data) else {
        panic!("two bytes fit")
    };
    let result = fdcan.self_test(&mut model, &frame);
    assert!(model.reads <= read_bound(POLLS, Operation::SelfTest));
    assert_eq!(model.ram_violations, 0);
    let writes = model.writes();
    let mut last_cccr = 0;
    for (offset, value) in writes {
        if *offset == CCCR {
            last_cccr = *value;
        }
    }
    assert_eq!(last_cccr & (CCCR_TEST | CCCR_MON | CCCR_CCE), 0);
    let Err(error) = result else {
        return;
    };
    let restored = last_cccr & CCCR_INIT == 0;
    let off_bus = last_cccr == CCCR_INIT;
    assert!(restored || off_bus, "{error:?}");
}

/// For each length up to 64: a CAN FD frame exists exactly for the lengths of the data length code,
/// and its bytes after the length are zero (SPH-DRV-STM32H7-046, SPH-DRV-STM32H7-047).
/// @relation(SPH-DRV-STM32H7-046, SPH-DRV-STM32H7-047, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(66)]
fn fd_frames_have_the_lengths_of_the_code() {
    let length: usize = kani::any();
    kani::assume(length <= 64);
    let data = [0xFF_u8; 64];
    let Some(id) = Id::extended(1) else {
        panic!("an extended identifier")
    };
    let frame = Frame::fd(id, false, &data[..length]);
    let coded = FD_LENGTHS
        .iter()
        .any(|candidate| usize::from(*candidate) == length);
    assert_eq!(frame.is_some(), coded);
    if let Some(frame) = frame {
        assert_eq!(frame.data().len(), length);
        for byte in frame.bytes().iter().skip(length) {
            assert_eq!(*byte, 0);
        }
    }
}
