// @relation(SPH-DRV-STM32H7-001, SPH-DRV-STM32H7-057, SPH-PORT-039, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the STM32H7 SPI driver against a model of the device.
#![allow(clippy::unwrap_used, missing_docs, reason = "test code")]

use std::collections::VecDeque;

use embedded_hal::spi::{Error as _, ErrorKind, MODE_0, MODE_3, SpiBus};
use hs_sophron_stm32h7_spi::{
    CFG1, CFG1_CRCSIZE_RESET, CFG2, CFG2_MASTER, CFG2_SSM, CR1, CR1_CSTART, CR1_SPE, CR1_SSI, CR2,
    Divider, Error, Health, IFCR, IFCR_ALL, MAX_POLLS, RXDR, Registers, SR, SR_MODF, SR_OVR,
    SR_RXP, SR_TXC, SR_TXP, Spi, TXDR, cfg1, cfg2, max_status_reads,
};

/// A device whose peer answers each byte with the byte plus one.
///
/// The model follows RM0433 chapter 50: a mode fault clears SPE and MASTER, an overrun stays set
/// until IFCR clears it, and a write of SPE = 0 empties both FIFOs.
#[derive(Default)]
struct Model {
    writes: Vec<(u32, u32)>,
    sent: Vec<u8>,
    cr1: u32,
    cfg1: u32,
    cfg2: u32,
    /// The bits that a read of CFG1 and a read of CFG2 flip, as a fault of the register does.
    flip_cfg1: u32,
    flip_cfg2: u32,
    /// The reads of CFG1 and CFG2.
    config_reads: u32,
    /// The bytes in the receive FIFO.
    rx: VecDeque<u8>,
    /// The byte in the transmit FIFO, which CSTART sends.
    tx: Option<u8>,
    /// The flags that stay set until IFCR clears them.
    sticky: u32,
    /// The status that each read of SR gives, in order, in place of the model.
    script: VecDeque<u32>,
    /// The status of each read after the script, in place of the model, when it is not zero.
    forced: u32,
    /// The status reads in the wait for TXC after an error, before the frame ends.
    busy_reads: u32,
    /// The status reads during which a received byte does not show as RXP.
    rx_delay: u32,
    /// A byte that arrives in the receive FIFO at the first status read.
    arriving: Option<u8>,
    /// Each write of SPE = 0, with the value of `busy_reads` at that time.
    disabled_while_busy: Vec<u32>,
    status_reads: u64,
}

impl Model {
    fn controller(&self) -> bool {
        self.cr1 & CR1_SPE != 0 && self.cfg2 & CFG2_MASTER != 0
    }

    /// The flags of the model with no script.
    fn status(&mut self) -> u32 {
        if !self.controller() {
            return self.sticky;
        }
        if self.busy_reads > 0 {
            self.busy_reads -= 1;
            return self.sticky;
        }
        if let Some(byte) = self.arriving.take() {
            self.rx.push_back(byte);
        }
        let mut status = self.sticky | SR_TXP;
        if self.tx.is_none() {
            status |= SR_TXC;
        }
        if self.rx_delay > 0 {
            self.rx_delay -= 1;
            return status;
        }
        if !self.rx.is_empty() {
            status |= SR_RXP;
        }
        status
    }
}

impl Model {
    /// CSTART sends the byte of the transmit FIFO, and the peer answers it.
    fn start_frame(&mut self) {
        if !self.controller() {
            return;
        }
        if let Some(byte) = self.tx.take() {
            self.rx.push_back(byte.wrapping_add(1));
        }
    }

    /// Takes the effect of a write of CR1.
    fn write_cr1(&mut self, value: u32) {
        if value & CR1_SPE == 0 {
            self.disabled_while_busy.push(self.busy_reads);
            // RM0433 50.4.12: the FIFOs are flushed when SPE is 0.
            self.rx.clear();
            self.tx = None;
        }
        if value & CR1_SPE != 0 {
            assert_eq!(
                self.sticky & SR_MODF,
                0,
                "SPE cannot be set while MODF is set"
            );
        }
        self.cr1 = value & !CR1_CSTART;
        if value & CR1_CSTART != 0 {
            self.start_frame();
        }
    }
}

impl Registers for Model {
    fn read(&mut self, offset: u32) -> u32 {
        if offset == CFG1 {
            self.config_reads += 1;
            return self.cfg1 ^ self.flip_cfg1;
        }
        if offset == CFG2 {
            self.config_reads += 1;
            return self.cfg2 ^ self.flip_cfg2;
        }
        assert_eq!(offset, SR);
        self.status_reads += 1;
        let status = self.script.pop_front().unwrap_or(self.forced);
        if status & SR_MODF != 0 {
            // RM0433 50.4.7: a mode fault clears SPE and MASTER.
            self.sticky |= SR_MODF;
            self.cr1 &= !CR1_SPE;
            self.cfg2 &= !CFG2_MASTER;
        }
        if status & SR_OVR != 0 {
            self.sticky |= SR_OVR;
        }
        if status != 0 {
            return status | self.sticky;
        }
        self.status()
    }

    fn write(&mut self, offset: u32, value: u32) {
        self.writes.push((offset, value));
        if offset == CR1 {
            self.write_cr1(value);
        }
        if offset == CFG2 {
            assert_eq!(self.cr1 & CR1_SPE, 0, "CFG2 is written with SPE = 0");
            self.cfg2 = value;
        }
        if offset == CFG1 {
            assert_eq!(self.cr1 & CR1_SPE, 0, "CFG1 is written with SPE = 0");
            self.cfg1 = value;
        }
        if offset == IFCR {
            self.sticky &= !value;
        }
    }

    fn read_byte(&mut self, offset: u32) -> u8 {
        assert_eq!(offset, RXDR);
        self.rx.pop_front().unwrap()
    }

    fn write_byte(&mut self, offset: u32, value: u8) {
        assert_eq!(offset, TXDR);
        self.sent.push(value);
        self.tx = Some(value);
    }
}

fn started() -> Spi<Model> {
    Spi::start(Model::default(), MODE_3, Divider::By8)
}

fn with(model: Model) -> Spi<Model> {
    Spi::start(model, MODE_3, Divider::By8)
}

/// The configuration writes of `start`, in order.
fn configuration() -> [(u32, u32); 6] {
    [
        (CR1, CR1_SSI),
        (IFCR, IFCR_ALL),
        (CFG2, cfg2(MODE_3)),
        (CFG1, cfg1(Divider::By8)),
        (CR2, 0),
        (CR1, CR1_SSI | CR1_SPE),
    ]
}

fn ends_with_configuration(model: &Model) -> bool {
    model.writes.ends_with(&configuration())
}

/// @relation(SPH-DRV-STM32H7-001, scope=function, role=Verifies)
/// @relation(SPH-DRV-STM32H7-006, scope=function, role=Verifies)
#[test]
fn start_configures_the_controller_and_enables_it() {
    let model = started().release();
    assert_eq!(model.writes, configuration());
}

/// @relation(SPH-DRV-STM32H7-006, scope=function, role=Verifies)
#[test]
fn the_clock_mode_sets_the_phase_and_the_polarity() {
    let master_ssm_afcntr = (1 << 22) | (1 << 26) | (1 << 31);
    assert_eq!(cfg2(MODE_0), master_ssm_afcntr);
    assert_eq!(cfg2(MODE_3), master_ssm_afcntr | (1 << 24) | (1 << 25));
    assert_eq!(
        cfg2(MODE_0) & (CFG2_MASTER | CFG2_SSM),
        CFG2_MASTER | CFG2_SSM
    );
}

/// @relation(SPH-DRV-STM32H7-006, scope=function, role=Verifies)
#[test]
fn the_divider_and_the_word_size_are_in_cfg1() {
    let dividers = [
        Divider::By2,
        Divider::By4,
        Divider::By8,
        Divider::By16,
        Divider::By32,
        Divider::By64,
        Divider::By128,
        Divider::By256,
    ];
    for (mbr, divider) in (0_u32..).zip(dividers) {
        assert_eq!(cfg1(divider), (mbr << 28) | (7 << 16) | 7, "{divider:?}");
    }
}

/// @relation(SPH-DRV-STM32H7-014, scope=function, role=Verifies)
#[test]
fn the_crc_size_stays_at_its_reset_value() {
    assert_eq!(CFG1_CRCSIZE_RESET, 0b00111 << 16);
    for divider in [Divider::By2, Divider::By256] {
        assert_eq!((cfg1(divider) >> 16) & 0x1F, 0b00111);
        assert_eq!(cfg1(divider) & (1 << 22), 0, "CRCEN is 0");
    }
}

/// @relation(SPH-DRV-STM32H7-015, scope=function, role=Verifies)
#[test]
fn the_transfer_size_is_zero_so_no_end_of_transfer_event_occurs() {
    let mut spi = started();
    let mut words = [1, 2];
    spi.transfer_in_place(&mut words).unwrap();
    let model = spi.release();
    for (offset, value) in &model.writes {
        if *offset == CR2 {
            assert_eq!(value & 0xFFFF, 0, "TSIZE is 0");
        }
    }
}

/// @relation(SPH-DRV-STM32H7-001, scope=function, role=Verifies)
#[test]
fn transfer_in_place_exchanges_each_byte() {
    let mut spi = started();
    let mut words = [0x72, 0x10, 0xFF];
    spi.transfer_in_place(&mut words).unwrap();
    assert_eq!(words, [0x73, 0x11, 0x00]);
    assert_eq!(spi.release().sent, [0x72, 0x10, 0xFF]);
}

/// @relation(SPH-DRV-STM32H7-001, scope=function, role=Verifies)
#[test]
fn transfer_runs_for_the_longer_buffer() {
    let mut spi = started();
    let mut read = [0; 3];
    spi.transfer(&mut read, &[5]).unwrap();
    assert_eq!(read, [6, 1, 1], "a short write sends zeros");
    let mut short = [0; 1];
    spi.transfer(&mut short, &[1, 2, 3]).unwrap();
    assert_eq!(short, [2]);
    assert_eq!(spi.release().sent, [5, 0, 0, 1, 2, 3]);
}

/// @relation(SPH-DRV-STM32H7-001, scope=function, role=Verifies)
#[test]
fn read_sends_zeros_and_write_discards_the_answer() {
    let mut spi = started();
    let mut read = [0; 2];
    spi.read(&mut read).unwrap();
    assert_eq!(read, [1, 1]);
    spi.write(&[9, 8]).unwrap();
    spi.flush().unwrap();
    assert_eq!(spi.release().sent, [0, 0, 9, 8]);
}

/// @relation(SPH-DRV-STM32H7-007, scope=function, role=Verifies)
/// @relation(SPH-PORT-039, scope=function, role=Verifies)
#[test]
fn a_device_that_does_not_respond_gives_a_timeout() {
    let mut spi = with(Model {
        script: VecDeque::from([0]),
        forced: 1 << 20,
        ..Model::default()
    });
    let error = spi.write(&[1]).unwrap_err();
    assert_eq!(error, Error::Timeout);
    assert_eq!(error.kind(), ErrorKind::Other);
    let model = spi.release();
    assert!(model.status_reads > u64::from(MAX_POLLS));
    assert!(ends_with_configuration(&model));
}

/// @relation(SPH-DRV-STM32H7-008, scope=function, role=Verifies)
#[test]
fn an_operation_reads_the_status_at_most_its_bound() {
    for forced in [1 << 20, SR_OVR, SR_MODF, 0] {
        let mut spi = with(Model {
            script: VecDeque::from([0, SR_TXP]),
            forced,
            ..Model::default()
        });
        let mut words = [1, 2, 3];
        let _ = spi.transfer_in_place(&mut words);
        let reads = spi.release().status_reads;
        assert!(
            reads <= max_status_reads(3),
            "{reads} status reads with the status {forced:#x}"
        );
    }
    assert_eq!(max_status_reads(3), 8 * u64::from(MAX_POLLS) + 1);
}

/// @relation(SPH-DRV-STM32H7-009, scope=function, role=Verifies)
/// @relation(SPH-DRV-STM32H7-010, scope=function, role=Verifies)
#[test]
fn an_error_flag_ends_the_transfer() {
    for (flag, error, kind) in [
        (SR_OVR, Error::Overrun, ErrorKind::Overrun),
        (SR_MODF, Error::ModeFault, ErrorKind::ModeFault),
    ] {
        let mut spi = with(Model {
            script: VecDeque::from([0, flag | SR_TXP]),
            ..Model::default()
        });
        let mut words = [0];
        assert_eq!(spi.transfer_in_place(&mut words), Err(error));
        assert_eq!(error.kind(), kind);
        assert!(spi.release().sent.is_empty());
    }
}

/// @relation(SPH-DRV-STM32H7-011, scope=function, role=Verifies)
#[test]
fn each_error_leaves_the_controller_enabled_with_empty_fifos_and_no_flag() {
    for flag in [SR_OVR, SR_MODF, 1 << 20] {
        let mut spi = with(Model {
            // The receive FIFO check, the first byte, then the flag on the second byte.
            script: VecDeque::from([0, SR_TXP, SR_RXP | SR_TXP, flag]),
            forced: 1 << 20,
            ..Model::default()
        });
        let mut words = [1, 2];
        assert!(spi.transfer_in_place(&mut words).is_err());
        let model = spi.release();
        assert!(ends_with_configuration(&model), "the flag {flag:#x}");
        assert!(model.controller());
        assert_eq!(model.sticky, 0);
        assert!(model.rx.is_empty());
        assert!(model.tx.is_none());
    }
}

/// @relation(SPH-DRV-STM32H7-011, scope=function, role=Verifies)
#[test]
fn an_operation_after_a_mode_fault_succeeds() {
    let mut spi = with(Model {
        script: VecDeque::from([0, SR_MODF]),
        ..Model::default()
    });
    assert_eq!(spi.write(&[1]), Err(Error::ModeFault));
    let mut words = [7];
    spi.transfer_in_place(&mut words).unwrap();
    assert_eq!(words, [8]);
}

/// @relation(SPH-DRV-STM32H7-012, scope=function, role=Verifies)
#[test]
fn a_late_byte_does_not_shift_the_next_operation() {
    // The byte of the first exchange arrives after the wait for RXP has timed out.
    let mut spi = with(Model {
        rx_delay: MAX_POLLS + 2,
        ..Model::default()
    });
    let mut words = [0x10];
    assert_eq!(spi.transfer_in_place(&mut words), Err(Error::Timeout));
    let mut words = [0x20, 0x30];
    spi.transfer_in_place(&mut words).unwrap();
    assert_eq!(
        words,
        [0x21, 0x31],
        "each byte is the answer of its own exchange"
    );
}

/// @relation(SPH-DRV-STM32H7-012, scope=function, role=Verifies)
#[test]
fn an_operation_does_not_start_while_the_receive_fifo_holds_a_byte() {
    let mut spi = with(Model {
        arriving: Some(0x99),
        ..Model::default()
    });
    let mut words = [0x55];
    assert_eq!(spi.transfer_in_place(&mut words), Err(Error::Stale));
    assert_eq!(words, [0]);
    let model = spi.release();
    assert!(model.sent.is_empty(), "no byte goes out");
    assert!(model.rx.is_empty(), "the reset empties the FIFO");
    assert!(ends_with_configuration(&model));
    let mut spi = with(Model {
        arriving: Some(0x99),
        ..Model::default()
    });
    let mut read = [0xEE; 2];
    assert_eq!(spi.read(&mut read), Err(Error::Stale));
    assert_eq!(read, [0, 0]);
}

/// @relation(SPH-DRV-STM32H7-013, scope=function, role=Verifies)
#[test]
fn a_failed_read_gives_zeros() {
    // The receive FIFO check, the first byte, then an overrun.
    let mut spi = with(Model {
        script: VecDeque::from([0, SR_TXP, SR_RXP | SR_TXP, SR_OVR]),
        ..Model::default()
    });
    let mut read = [0xEE; 3];
    assert_eq!(spi.read(&mut read), Err(Error::Overrun));
    assert_eq!(read, [0, 0, 0]);
    let mut read = [0xEE; 3];
    let mut model = spi.release();
    model.script = VecDeque::from([0, SR_TXP, SR_RXP | SR_TXP, SR_OVR]);
    let mut spi = with(model);
    assert_eq!(spi.transfer(&mut read, &[1]), Err(Error::Overrun));
    assert_eq!(read, [0, 0, 0]);
}

/// @relation(SPH-DRV-STM32H7-016, scope=function, role=Verifies)
#[test]
fn the_peripheral_is_disabled_only_after_the_last_frame() {
    let mut spi = with(Model {
        script: VecDeque::from([0, SR_TXP, SR_OVR]),
        busy_reads: 5,
        ..Model::default()
    });
    assert_eq!(spi.write(&[1, 2]), Err(Error::Overrun));
    let model = spi.release();
    assert_eq!(
        model.disabled_while_busy.last(),
        Some(&0),
        "SPE goes low after TXC"
    );
}

/// @relation(SPH-DRV-STM32H7-016, scope=function, role=Verifies)
#[test]
fn a_frame_that_does_not_end_still_gives_a_reset_after_the_timeout() {
    let mut spi = with(Model {
        script: VecDeque::from([0, SR_TXP, SR_OVR]),
        busy_reads: MAX_POLLS + 10,
        ..Model::default()
    });
    assert_eq!(spi.write(&[1]), Err(Error::Overrun));
    let model = spi.release();
    assert!(ends_with_configuration(&model));
}

/// @relation(SPH-DRV-STM32H7-057, scope=function, role=Verifies)
#[test]
fn health_states_that_each_configuration_register_equals_the_value_of_the_start() {
    let mut spi = started();
    assert_eq!(
        spi.health(),
        Health {
            cfg1_intact: true,
            cfg2_intact: true
        }
    );
}

/// @relation(SPH-DRV-STM32H7-057, scope=function, role=Verifies)
#[test]
fn health_names_the_register_that_differs_from_the_value_of_the_start() {
    let cfg1_fault = Model {
        flip_cfg1: 1 << 28,
        ..Model::default()
    };
    assert_eq!(
        with(cfg1_fault).health(),
        Health {
            cfg1_intact: false,
            cfg2_intact: true
        }
    );
    let cfg2_fault = Model {
        flip_cfg2: 1 << 24,
        ..Model::default()
    };
    assert_eq!(
        with(cfg2_fault).health(),
        Health {
            cfg1_intact: true,
            cfg2_intact: false
        }
    );
}

/// @relation(SPH-DRV-STM32H7-057, SPH-PORT-089, SPH-PORT-090, scope=function, role=Verifies)
#[test]
fn health_reads_only_the_two_registers_and_writes_and_waits_for_nothing() {
    let spi = started();
    let start_writes = spi.release().writes.len();
    let mut spi = started();
    let _ = spi.health();
    let model = spi.release();
    assert_eq!(model.config_reads, 2);
    assert_eq!(model.status_reads, 0, "health waits for no status");
    assert_eq!(
        model.writes.len(),
        start_writes,
        "health writes no register"
    );
}
