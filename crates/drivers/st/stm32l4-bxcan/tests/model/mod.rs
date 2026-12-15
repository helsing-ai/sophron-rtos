// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! A model of one bxCAN controller for the host tests, built from RM0394 Rev 5, chapter 45.
//!
//! The model follows these rules of the manual:
//!
//! - The mode follows CAN_MCR.INRQ and CAN_MCR.SLEEP: SLEEP = 1 gives Sleep mode (SLAK = 1), INRQ
//!   = 1 with SLEEP = 0 gives initialisation mode (INAK = 1), and both at 0 give normal mode when
//!   the bus is idle (section 45.4, figure 485). A change shows after `lag` reads of CAN_MSR. An
//!   entry into initialisation mode from normal mode waits for the end of the current transfer,
//!   which never comes while `busy` is true. A bus-off does not change the mode.
//! - CAN_BTR takes a write only in initialisation mode (section 45.9.1). A change of an option of
//!   CAN_MCR outside initialisation mode (section 45.4.1), and TTCM = 1 (ES0318 Rev 11, section
//!   2.21.1), are violations. A write of CAN_MCR.RESET is a software master reset: CAN_MCR takes
//!   its reset value, receive FIFO 0 empties and the controller enters Sleep mode (page 1519).
//! - CAN_FM1R, CAN_FS1R and CAN_FFA1R take a write only while CAN_FMR.FINIT is 1, and the setting
//!   of an active filter bank must not change (sections 45.7.4 and 45.9.4). A filter bank register
//!   takes a write only while its FACT bit is 0 or FINIT is 1. A change of the reserved bits of
//!   CAN_FMR is a violation (page 1534).
//! - A transmit mailbox takes a write only while it is empty (section 45.9.3). TXRQ makes it
//!   pending, and ABRQ aborts a pending mailbox at once (section 45.7.1). With TXFP = 1 the
//!   mailboxes go out in the order of the requests, else by identifier, then by mailbox number.
//!   The manual does not say which empty mailbox CAN_TSR.CODE gives; the model gives the lowest.
//! - The 32-bit filters in mask mode and in list mode compare the frame word of figure 491:
//!   the identifier, IDE and RTR. The model does not hold the 16-bit filters; an active one is a
//!   violation. Receive FIFO 0 has three stages, FULL, FOVR, the lock of RFLM, and the release of
//!   RFOM (sections 45.7.3 and 45.7.4). FIFO 1 only counts its frames.
//! - CAN_ESR gives REC, the low byte of TEC, EWGF at 96, EPVF above 127, BOFF and LEC. Software
//!   can write only LEC (page 1527). With ABOM = 1 the bus-off state ends after 128 sequences of 11
//!   recessive bits in normal mode (section 45.7.6).
//! - The manual does not define the data bytes after the length of a received frame; the model
//!   fills them with [`STALE_BYTE`]. The TIME field of a received frame is never 0.
//! - A write to a register in `ignored` has no effect, so that a test can make a read-back fail.
//!
//! The model records each violation. A test that ends with one fails.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use hs_sophron_stm32l4_bxcan::Registers;
use hs_sophron_stm32l4_bxcan::regs::{
    BTR, BTR_FIELDS, DLC_MASK, ESR, ESR_BOFF, ESR_EPVF, ESR_EWGF, ESR_LEC_MASK, ESR_LEC_SHIFT,
    ESR_REC_SHIFT, ESR_TEC_SHIFT, F0R1, FA1R, FFA1R, FILTER_BANK_STRIDE, FILTER_BITS, FM1R, FMR,
    FMR_FINIT, FMR_RESERVED, FMR_RESET, FS1R, ID_IDE, ID_RTR, ID_SHIFT, ID_TXRQ, IER, IER_ALL,
    MAILBOX_STRIDE, MCR, MCR_CONTROL, MCR_INRQ, MCR_RESET, MCR_RFLM, MCR_SLEEP, MCR_TTCM, MCR_TXFP,
    MSR, MSR_INAK, MSR_SLAK, RDH0R, RF0R, RF0R_FMP, RF0R_FOVR, RF0R_FULL, RF0R_RFOM, RI0R, TI0R,
    TSR, TSR_CODE_SHIFT, TSR_TME0,
};

/// The reset value of CAN_MCR (page 1518): SLEEP and DBF.
pub const MCR_RESET_VALUE: u32 = 0x0001_0002;
/// The reset value of CAN_BTR (page 1527).
pub const BTR_RESET_VALUE: u32 = 0x0123_0000;
/// The byte after the length of a received frame.
pub const STALE_BYTE: u8 = 0xEE;
/// The value of a register that the manual gives as undefined after reset.
const UNDEFINED: u32 = 0xA5A5_A5A4;
/// The sequences of 11 recessive bits that end the bus-off state (section 45.7.6).
const RECOVERY_SEQUENCES: u32 = 128;
/// CAN_MSR.RX and CAN_MSR.SAMP of a recessive bus (page 1520). The driver must mask them.
const MSR_RECESSIVE: u32 = 0xC00;
/// CAN_TDTxR.TGT (page 1530).
const TDT_TGT: u32 = 1 << 8;
/// The offset of the last transmit mailbox register, CAN_TDH2R.
const LAST_MAILBOX: u32 = 0x1AC;
/// The offset of the last filter bank register, CAN_F13R2.
const LAST_BANK: u32 = 0x2AC;
/// The filter banks.
const BANKS: usize = 14;
/// The stages of receive FIFO 0.
const STAGES: usize = 3;
/// CAN_TSR.RQCPx and CAN_TSR.TXOKx of mailbox 0; mailbox x is 8 × x bits higher.
const COMPLETED_OK: u32 = 0b11;
/// The status bits of mailbox 0 in CAN_TSR: RQCP, TXOK, ALST and TERR.
const MAILBOX_STATUS: u32 = 0xF;

/// A frame on the bus.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BusFrame {
    pub id: u32,
    pub extended: bool,
    pub remote: bool,
    pub dlc: u32,
    pub data: Vec<u8>,
}

impl BusFrame {
    /// An extended data frame with the DLC of its data.
    pub fn extended(id: u32, data: &[u8]) -> BusFrame {
        BusFrame {
            id,
            extended: true,
            remote: false,
            dlc: u32::try_from(data.len()).expect("a frame holds at most 8 bytes"),
            data: data.to_vec(),
        }
    }

    /// A standard data frame with the DLC of its data.
    pub fn standard(id: u32, data: &[u8]) -> BusFrame {
        BusFrame {
            extended: false,
            ..BusFrame::extended(id, data)
        }
    }

    /// The remote frame of the same identifier, with no data.
    pub fn remote(self) -> BusFrame {
        BusFrame {
            remote: true,
            data: Vec::new(),
            ..self
        }
    }

    /// The frame word of figure 491 and of CAN_RIxR: the identifier, IDE and RTR.
    fn word(&self) -> u32 {
        let mut word = self.id << 21;
        if self.extended {
            word = (self.id << ID_SHIFT) | ID_IDE;
        }
        if self.remote {
            word |= ID_RTR;
        }
        word
    }

    /// The frame of the four registers of a mailbox.
    fn from_words(words: [u32; 4]) -> BusFrame {
        let extended = words[0] & ID_IDE != 0;
        let mut id = words[0] >> 21;
        if extended {
            id = words[0] >> ID_SHIFT;
        }
        let dlc = words[1] & DLC_MASK;
        let length = usize::try_from(dlc.min(8)).expect("8 fits");
        let mut bytes = words[2].to_le_bytes().to_vec();
        bytes.extend_from_slice(&words[3].to_le_bytes());
        bytes.truncate(length);
        BusFrame {
            id,
            extended,
            remote: words[0] & ID_RTR != 0,
            dlc,
            data: bytes,
        }
    }
}

/// The mode of the controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Sleep,
    Initialisation,
    Normal,
}

/// One register access of the driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Read(u32),
    Write(u32, u32),
}

/// One transmit mailbox: CAN_TIxR with no TXRQ, CAN_TDTxR, CAN_TDLxR and CAN_TDHxR.
#[derive(Clone, Copy, Debug)]
struct Mailbox {
    pending: bool,
    sequence: u64,
    words: [u32; 4],
}

/// The model of one bxCAN controller.
pub struct Model {
    pub mcr: u32,
    pub mode: Mode,
    pub lag: u32,
    lag_left: u32,
    pub bus_idle: bool,
    pub busy: bool,
    pub btr: u32,
    pub ier: u32,
    pub fmr: u32,
    pub fm1r: u32,
    pub fs1r: u32,
    pub ffa1r: u32,
    pub fa1r: u32,
    pub banks: [[u32; 2]; BANKS],
    mailboxes: [Mailbox; 3],
    completed: u32,
    next_sequence: u64,
    pub fifo: VecDeque<[u32; 4]>,
    pub fifo1: usize,
    pub full: bool,
    pub overrun: bool,
    pub stuck_release: bool,
    release_requested: bool,
    pub tec: u32,
    pub rec: u32,
    pub lec: u32,
    pub bus_off: bool,
    recessive: u32,
    time: u32,
    pub bus: Vec<BusFrame>,
    pub accesses: Vec<Access>,
    /// The mode of the controller at each write, with the offset.
    pub write_modes: Vec<(u32, Mode)>,
    pub ignored: BTreeSet<u32>,
    /// For each offset, the bits that read as 0 and the bits that read as 1, whatever the register
    /// holds: a stuck bit.
    pub stuck: BTreeMap<u32, (u32, u32)>,
    pub violations: Vec<String>,
}

impl Model {
    /// A controller after a hardware reset: Sleep mode, with the reset values of the manual.
    pub fn new() -> Model {
        let mailbox = Mailbox {
            pending: false,
            sequence: 0,
            words: [UNDEFINED; 4],
        };
        Model {
            mcr: MCR_RESET_VALUE,
            mode: Mode::Sleep,
            lag: 2,
            lag_left: 0,
            bus_idle: true,
            busy: false,
            btr: BTR_RESET_VALUE,
            ier: 0,
            fmr: FMR_RESET,
            fm1r: 0,
            fs1r: 0,
            ffa1r: 0,
            fa1r: 0,
            banks: [[UNDEFINED; 2]; BANKS],
            mailboxes: [mailbox; 3],
            completed: 0,
            next_sequence: 0,
            fifo: VecDeque::new(),
            fifo1: 0,
            full: false,
            overrun: false,
            stuck_release: false,
            release_requested: false,
            tec: 0,
            rec: 0,
            lec: 0,
            bus_off: false,
            recessive: 0,
            time: 0,
            bus: Vec::new(),
            accesses: Vec::new(),
            write_modes: Vec::new(),
            ignored: BTreeSet::new(),
            stuck: BTreeMap::new(),
            violations: Vec::new(),
        }
    }

    /// A controller as a bootloader can leave it: in normal mode with other options, interrupts
    /// enabled, loopback and silent mode, other filters, two frames and an overrun in FIFO 0, an
    /// error code, and a pending transmit mailbox.
    pub fn after_bootloader() -> Model {
        let mut model = Model::new();
        model.mcr = hs_sophron_stm32l4_bxcan::regs::MCR_ABOM
            | hs_sophron_stm32l4_bxcan::regs::MCR_AWUM
            | hs_sophron_stm32l4_bxcan::regs::MCR_NART;
        model.mode = Mode::Normal;
        model.btr = 0xC012_0009;
        model.ier = 0x0000_8F13;
        model.fmr = FMR_RESERVED;
        model.fm1r = 0b10;
        model.fs1r = FILTER_BITS;
        model.ffa1r = 0b10;
        model.fa1r = 0b11;
        model.banks[0] = [0, 0];
        model.banks[1] = [0x1234, 0x5678];
        model.deliver(&BusFrame::standard(0x123, &[1]));
        model.deliver(&BusFrame::extended(0x456, &[2, 3]));
        model.overrun = true;
        model.lec = 3;
        model.tec = 5;
        model.request(1, &BusFrame::extended(0x777, &[9]));
        model
    }

    /// Writes a frame into mailbox `number` and makes it pending, as an earlier user did.
    fn request(&mut self, number: usize, frame: &BusFrame) {
        let words = frame_words(frame, 0, 0);
        self.mailboxes[number] = Mailbox {
            pending: true,
            sequence: self.next_sequence,
            words,
        };
        self.next_sequence += 1;
    }

    fn violate(&mut self, text: &str) {
        self.violations.push(text.to_string());
    }

    /// The writes of the driver, in order.
    pub fn writes(&self) -> Vec<(u32, u32)> {
        let mut writes = Vec::new();
        for access in &self.accesses {
            if let Access::Write(offset, value) = access {
                writes.push((*offset, *value));
            }
        }
        writes
    }

    /// The number of reads of the driver.
    pub fn reads(&self) -> u64 {
        let count = self
            .accesses
            .iter()
            .filter(|access| matches!(access, Access::Read(_)))
            .count();
        u64::try_from(count).expect("a count fits")
    }

    /// The number of pending transmit mailboxes.
    pub fn pending(&self) -> usize {
        self.mailboxes
            .iter()
            .filter(|mailbox| mailbox.pending)
            .count()
    }

    /// The target mode of CAN_MCR.
    fn target(&self) -> Mode {
        if self.mcr & MCR_SLEEP != 0 {
            return Mode::Sleep;
        }
        if self.mcr & MCR_INRQ != 0 {
            return Mode::Initialisation;
        }
        Mode::Normal
    }

    /// Tells whether the controller can reach `target` now.
    fn can_reach(&self, target: Mode) -> bool {
        match target {
            Mode::Sleep => true,
            Mode::Initialisation => !(self.busy && self.mode == Mode::Normal),
            Mode::Normal => self.bus_idle,
        }
    }

    /// Moves the mode towards the target, after the lag.
    fn advance(&mut self) {
        let target = self.target();
        if target == self.mode || !self.can_reach(target) {
            return;
        }
        if self.lag_left > 0 {
            self.lag_left -= 1;
            return;
        }
        self.mode = target;
    }

    fn read_msr(&mut self) -> u32 {
        self.advance();
        let mode = match self.mode {
            Mode::Sleep => MSR_SLAK,
            Mode::Initialisation => MSR_INAK,
            Mode::Normal => 0,
        };
        mode | MSR_RECESSIVE
    }

    fn write_mcr(&mut self, value: u32) {
        if value & MCR_RESET != 0 {
            self.master_reset();
            return;
        }
        let options = MCR_CONTROL & !(MCR_INRQ | MCR_SLEEP);
        if (value ^ self.mcr) & options != 0 && self.mode != Mode::Initialisation {
            self.violate("CAN_MCR option changed outside initialisation mode (section 45.4.1)");
        }
        if value & MCR_TTCM != 0 {
            self.violate("CAN_MCR.TTCM = 1 (ES0318, section 2.21.1)");
        }
        let before = self.target();
        self.mcr = value & MCR_CONTROL;
        if self.target() != before {
            self.lag_left = self.lag;
        }
    }

    /// The software master reset of CAN_MCR.RESET (page 1519).
    pub fn master_reset(&mut self) {
        self.mcr = MCR_RESET_VALUE;
        self.fifo.clear();
        self.mode = Mode::Sleep;
    }

    fn write_btr(&mut self, value: u32) {
        if self.mode != Mode::Initialisation {
            self.violate("CAN_BTR written outside initialisation mode (section 45.9.1)");
            return;
        }
        if value & !BTR_FIELDS != 0 {
            self.violate("CAN_BTR reserved bit set (page 1528)");
        }
        self.btr = value & BTR_FIELDS;
    }

    fn write_ier(&mut self, value: u32) {
        if value & !IER_ALL != 0 {
            self.violate("CAN_IER reserved bit set (page 1525)");
        }
        self.ier = value & IER_ALL;
    }

    fn write_fmr(&mut self, value: u32) {
        if value & !FMR_FINIT != FMR_RESERVED {
            self.violate("CAN_FMR reserved bits changed (page 1534)");
        }
        self.fmr = value;
    }

    /// Writes CAN_FM1R, CAN_FS1R or CAN_FFA1R.
    fn write_filter_setting(&mut self, offset: u32, value: u32) {
        if self.fmr & FMR_FINIT == 0 {
            self.violate("filter setting written while FINIT = 0 (section 45.9.4)");
            return;
        }
        let setting = match offset {
            FM1R => &mut self.fm1r,
            FS1R => &mut self.fs1r,
            _ => &mut self.ffa1r,
        };
        let changed = (*setting ^ value) & self.fa1r != 0;
        *setting = value & FILTER_BITS;
        if changed {
            self.violate("setting of an active filter bank changed (section 45.7.4)");
        }
    }

    fn write_bank(&mut self, offset: u32, value: u32) {
        let (bank, register) = bank_of(offset);
        let active = self.fa1r & (1 << bank) != 0;
        if active && self.fmr & FMR_FINIT == 0 {
            self.violate("active filter bank written while FINIT = 0 (page 1536)");
            return;
        }
        self.banks[bank][register] = value;
    }

    fn read_mailbox(&self, offset: u32) -> u32 {
        let (number, register) = mailbox_of(offset);
        let mailbox = self.mailboxes[number];
        if register == 0 && mailbox.pending {
            return mailbox.words[0] | ID_TXRQ;
        }
        mailbox.words[register]
    }

    fn write_mailbox(&mut self, offset: u32, value: u32) {
        let (number, register) = mailbox_of(offset);
        if self.mailboxes[number].pending {
            self.violate("transmit mailbox written while pending (section 45.9.3)");
            return;
        }
        if register == 0 && value & ID_TXRQ != 0 {
            self.mailboxes[number].pending = true;
            self.mailboxes[number].sequence = self.next_sequence;
            self.next_sequence += 1;
            self.completed &= !(MAILBOX_STATUS << (8 * number));
        }
        self.mailboxes[number].words[register] = value & !(ID_TXRQ * u32::from(register == 0));
    }

    fn tsr(&self) -> u32 {
        let mut value = self.completed;
        for (number, mailbox) in self.mailboxes.iter().enumerate() {
            if !mailbox.pending {
                value |= TSR_TME0 << number;
            }
        }
        value | (self.code() << TSR_CODE_SHIFT)
    }

    /// CAN_TSR.CODE: the lowest empty mailbox, else the last that was requested.
    fn code(&self) -> u32 {
        let empty = self.mailboxes.iter().position(|mailbox| !mailbox.pending);
        let last = (0..3).max_by_key(|number| self.mailboxes[*number].sequence);
        let number = empty.or(last).expect("three mailboxes");
        u32::try_from(number).expect("a mailbox number fits")
    }

    fn write_tsr(&mut self, value: u32) {
        for number in 0..3 {
            let shift = 8 * u32::try_from(number).expect("fits");
            let abort = value & (1 << (7 + shift)) != 0;
            if abort && self.mailboxes[number].pending {
                self.mailboxes[number].pending = false;
                self.completed = (self.completed & !(MAILBOX_STATUS << shift)) | (1 << shift);
            }
            if value & (1 << shift) != 0 {
                self.completed &= !(MAILBOX_STATUS << shift);
            }
        }
    }

    fn rf0r(&self) -> u32 {
        let mut value = u32::try_from(self.fifo.len()).expect("three stages") & RF0R_FMP;
        if self.full {
            value |= RF0R_FULL;
        }
        if self.overrun {
            value |= RF0R_FOVR;
        }
        if self.release_requested {
            value |= RF0R_RFOM;
        }
        value
    }

    fn write_rf0r(&mut self, value: u32) {
        if value & RF0R_FOVR != 0 {
            self.overrun = false;
        }
        if value & RF0R_FULL != 0 {
            self.full = false;
        }
        if value & RF0R_RFOM == 0 {
            return;
        }
        if self.stuck_release {
            self.release_requested = true;
            return;
        }
        self.fifo.pop_front();
    }

    fn read_output(&self, offset: u32) -> u32 {
        let register = usize::try_from((offset - RI0R) / 4).expect("fits");
        self.fifo.front().map_or(UNDEFINED, |words| words[register])
    }

    fn esr(&self) -> u32 {
        let mut flags = 0;
        if self.tec >= 96 || self.rec >= 96 {
            flags |= ESR_EWGF;
        }
        if self.tec > 127 || self.rec > 127 {
            flags |= ESR_EPVF;
        }
        if self.bus_off {
            flags |= ESR_BOFF;
        }
        let counters = (self.rec << ESR_REC_SHIFT) | ((self.tec & 0xFF) << ESR_TEC_SHIFT);
        counters | (self.lec << ESR_LEC_SHIFT) | flags
    }

    fn write_esr(&mut self, value: u32) {
        self.lec = (value >> ESR_LEC_SHIFT) & ESR_LEC_MASK;
    }

    fn read_register(&mut self, offset: u32) -> u32 {
        match offset {
            MCR => self.mcr,
            MSR => self.read_msr(),
            TSR => self.tsr(),
            RF0R => self.rf0r(),
            IER => self.ier,
            ESR => self.esr(),
            BTR => self.btr,
            FMR => self.fmr,
            FM1R => self.fm1r,
            FS1R => self.fs1r,
            FFA1R => self.ffa1r,
            FA1R => self.fa1r,
            TI0R..=LAST_MAILBOX => self.read_mailbox(offset),
            RI0R..=RDH0R => self.read_output(offset),
            F0R1..=LAST_BANK => self.banks[bank_of(offset).0][bank_of(offset).1],
            _ => {
                self.violate("read of an offset that the driver does not use");
                0
            }
        }
    }

    fn write_register(&mut self, offset: u32, value: u32) {
        match offset {
            MCR => self.write_mcr(value),
            TSR => self.write_tsr(value),
            RF0R => self.write_rf0r(value),
            IER => self.write_ier(value),
            ESR => self.write_esr(value),
            BTR => self.write_btr(value),
            FMR => self.write_fmr(value),
            FM1R | FS1R | FFA1R => self.write_filter_setting(offset, value),
            FA1R => self.fa1r = value & FILTER_BITS,
            TI0R..=LAST_MAILBOX => self.write_mailbox(offset, value),
            F0R1..=LAST_BANK => self.write_bank(offset, value),
            _ => self.violate("write of a read-only or undefined offset"),
        }
    }

    /// Offers a frame from the bus. Gives true when a FIFO stored it.
    pub fn deliver(&mut self, frame: &BusFrame) -> bool {
        let receiving = self.mode == Mode::Normal && !self.bus_off && self.fmr & FMR_FINIT == 0;
        if !receiving {
            return false;
        }
        let Some(fifo) = self.accepting_fifo(frame.word()) else {
            return false;
        };
        if fifo == 1 {
            self.fifo1 += 1;
            return true;
        }
        self.time = (self.time.wrapping_add(0x1111) & 0xFFFF) | 1;
        self.store(frame_words(frame, self.time, 0))
    }

    /// Puts the words of a received frame into FIFO 0 with no filter, as a fault would.
    pub fn inject(&mut self, words: [u32; 4]) {
        self.fifo.push_back(words);
    }

    /// Gives the FIFO of the first active filter bank that the frame word matches.
    fn accepting_fifo(&mut self, word: u32) -> Option<u32> {
        for bank in 0..BANKS {
            let bit = 1 << bank;
            if self.fa1r & bit == 0 {
                continue;
            }
            if self.fs1r & bit == 0 {
                self.violate("an active 16-bit filter bank is not in the model");
                continue;
            }
            if self.bank_matches(bank, word) {
                return Some(u32::from(self.ffa1r & bit != 0));
            }
        }
        None
    }

    fn bank_matches(&self, bank: usize, word: u32) -> bool {
        let [first, second] = self.banks[bank];
        if self.fm1r & (1 << bank) != 0 {
            return word == first || word == second;
        }
        (word ^ first) & second == 0
    }

    /// Stores the words of a frame in FIFO 0. Gives true when the new frame is in the FIFO.
    fn store(&mut self, words: [u32; 4]) -> bool {
        if self.fifo.len() < STAGES {
            self.fifo.push_back(words);
            self.full |= self.fifo.len() == STAGES;
            return true;
        }
        self.overrun = true;
        if self.mcr & MCR_RFLM != 0 {
            return false;
        }
        self.fifo.pop_back();
        self.fifo.push_back(words);
        true
    }

    /// Sends each pending mailbox in the order of the transmit priority, while the controller is in
    /// normal mode and not in the bus-off state.
    pub fn run_bus(&mut self) {
        while self.send_one() {}
    }

    /// Sends the pending mailbox of the highest transmit priority. Gives false when none can go.
    pub fn send_one(&mut self) -> bool {
        let Some(number) = self.next_mailbox() else {
            return false;
        };
        let words = self.mailboxes[number].words;
        if words[1] & TDT_TGT != 0 {
            self.violate("CAN_TDTxR.TGT set (page 1530)");
        }
        self.bus.push(BusFrame::from_words(words));
        self.mailboxes[number].pending = false;
        self.completed |= COMPLETED_OK << (8 * number);
        true
    }

    fn next_mailbox(&self) -> Option<usize> {
        if self.mode != Mode::Normal || self.bus_off {
            return None;
        }
        let pending = (0..3).filter(|number| self.mailboxes[*number].pending);
        if self.mcr & MCR_TXFP != 0 {
            return pending.min_by_key(|number| self.mailboxes[*number].sequence);
        }
        pending.min_by_key(|number| (self.mailboxes[*number].words[0] >> ID_SHIFT, *number))
    }

    /// Puts the controller in the bus-off state: TEC above 255.
    pub fn force_bus_off(&mut self) {
        self.tec = 256;
        self.bus_off = true;
        self.recessive = 0;
    }

    /// Monitors `count` sequences of 11 recessive bits. With ABOM = 1 in normal mode, the 128th
    /// ends the bus-off state and resets the counters. In initialisation mode the controller does
    /// not monitor CANRX (section 45.7.6).
    pub fn recessive_sequences(&mut self, count: u32) {
        let counting = self.bus_off && self.mode == Mode::Normal;
        if !counting || self.mcr & hs_sophron_stm32l4_bxcan::regs::MCR_ABOM == 0 {
            return;
        }
        self.recessive += count;
        if self.recessive >= RECOVERY_SEQUENCES {
            self.bus_off = false;
            self.tec = 0;
            self.rec = 0;
        }
    }
}

impl Registers for Model {
    fn read(&mut self, offset: u32) -> u32 {
        self.accesses.push(Access::Read(offset));
        let value = self.read_register(offset);
        let (low, high) = self.stuck.get(&offset).copied().unwrap_or((0, 0));
        (value & !low) | high
    }

    fn write(&mut self, offset: u32, value: u32) {
        self.accesses.push(Access::Write(offset, value));
        self.write_modes.push((offset, self.mode));
        if self.ignored.contains(&offset) {
            return;
        }
        self.write_register(offset, value);
    }
}

/// The four registers of a mailbox that holds `frame`: the identifier word, the DLC with `time` in
/// TIME and `index` in FMI, and the data, with [`STALE_BYTE`] after the data.
fn frame_words(frame: &BusFrame, time: u32, index: u32) -> [u32; 4] {
    let mut bytes = [STALE_BYTE; 8];
    for (slot, byte) in bytes.iter_mut().zip(&frame.data) {
        *slot = *byte;
    }
    let low = u32::from_le_bytes(bytes[..4].try_into().expect("four bytes"));
    let high = u32::from_le_bytes(bytes[4..].try_into().expect("four bytes"));
    [
        frame.word(),
        (time << 16) | (index << 8) | frame.dlc,
        low,
        high,
    ]
}

/// The mailbox number and the register number of a transmit mailbox offset.
fn mailbox_of(offset: u32) -> (usize, usize) {
    let index = offset - TI0R;
    let number = usize::try_from(index / MAILBOX_STRIDE).expect("fits");
    let register = usize::try_from((index % MAILBOX_STRIDE) / 4).expect("fits");
    (number, register)
}

/// The bank number and the register number of a filter bank offset.
fn bank_of(offset: u32) -> (usize, usize) {
    let index = offset - F0R1;
    let bank = usize::try_from(index / FILTER_BANK_STRIDE).expect("fits");
    let register = usize::try_from((index % FILTER_BANK_STRIDE) / 4).expect("fits");
    (bank, register)
}
