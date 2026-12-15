// @relation(SPH-LIB-DEV-078, SPH-LIB-DEV-079, SPH-LIB-DEV-080, SPH-LIB-DEV-063, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! A model of the RM3100 for the host tests, built from the user manual (Doc 1017252 V16.0).
//!
//! The model holds the register file, a clock that the delay advances, continuous mode, DRDY and
//! the built-in self test. It follows these rules of the manual:
//!
//! - A read of CMM and a write to TMRC end continuous mode (section 5.2).
//! - A write to POLL while continuous mode runs gets a NACK (sections 4.5.1 and 5.2).
//! - A write to a register that the manual does not define, to a read-only register, or with a
//!   reserved bit set, gets a NACK and counts as a violation.
//! - With the default HSHAKE, a write clears DRDY and a read of the results clears DRDY.
//! - The cycle count limits the rate of continuous mode (table 3-1 and section 5.2.1).
//!
//! The model records each violation. A test that finishes with a violation fails.

use std::cell::{RefCell, RefMut};
use std::rc::Rc;

use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::{ErrorKind, ErrorType, I2c, NoAcknowledgeSource, Operation};

use crate::rm3100::{
    ADDRESS, BIST_OK_MASK, BIST_STE, CMM_CMX, CMM_CMY, CMM_CMZ, CMM_START, HSHAKE_DRC0,
    HSHAKE_DRC1, POLL_3_AXES, REG_BIST, REG_CCX, REG_CMM, REG_HSHAKE, REG_MX, REG_POLL, REG_REVID,
    REG_STATUS, REG_TMRC, RESULT_LEN, STATUS_DRDY, TMRC_BASE, TMRC_DEFAULT,
};

/// The REVID of the model. The manual gives no value, and the driver does not compare it.
pub const MODEL_REVID: u8 = 0x2B;

const POWER_UP_HSHAKE: u8 = 0x1B;
const REGISTER_SPACE: usize = 0x80;
// Bits 7 and 1 of CMM are reserved (section 5.2). The bit table shows bit 3 as 0, and the examples
// of sections 5.7.2 and 5.8.3 write 0x79, which sets it. Its meaning is open, so the model accepts
// it and a run on the part settles the CMM value.
const CMM_RESERVED: u8 = 0b1000_0010;
const POLL_RESERVED: u8 = 0b1000_1111;
const BIST_READ_ONLY: u8 = BIST_OK_MASK;
const HSHAKE_WRITABLE: u8 = HSHAKE_DRC0 | HSHAKE_DRC1;
const LAST_CYCLE_COUNT_REG: u8 = 0x09;
const LAST_RESULT_REG: u8 = 0x2C;
const FIRST_TMRC_ENTRY: u8 = 0x92;
// The time between readings of table 5-4 (page 33), from TMRC 0x92 to 0x9F, in ns.
const TMRC_INTERVALS_NS: [u64; 14] = [
    1_700_000,
    3_000_000,
    7_000_000,
    13_000_000,
    27_000_000,
    55_000_000,
    110_000_000,
    220_000_000,
    440_000_000,
    800_000_000,
    1_600_000_000,
    3_300_000_000,
    6_700_000_000,
    13_000_000_000,
];
// The 3-axis time of one measurement for a cycle count of 1: 3 / 440 Hz at 200 counts (table 3-1).
const MEASUREMENT_NS_PER_COUNT: u64 = 34_091;
const SINGLE_MEASUREMENT_NS: u64 = 2_000_000;
const PERCENT: u64 = 100;

/// One write transaction that the driver sent: the register and the data bytes after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Write {
    /// The register of the write.
    pub reg: u8,
    /// The data bytes after the register.
    pub data: Vec<u8>,
}

/// One read that the driver sent: the first register and the number of bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Read {
    /// The first register of the read.
    pub reg: u8,
    /// The number of bytes.
    pub len: usize,
}

#[derive(Clone, Copy)]
struct Pending {
    end_ns: u64,
    bist: bool,
}

/// The state of the part and the record of what the driver did.
pub struct State {
    regs: [u8; REGISTER_SPACE],
    drdy: bool,
    pending: Option<Pending>,
    next_sample_ns: Option<u64>,
    // The register that the last write transaction addressed. A read starts there.
    pointer: Option<u8>,
    /// The time in ns, advanced by the delay.
    pub now_ns: u64,
    /// True while continuous measurement mode runs.
    pub continuous: bool,
    /// The raw counts that the next measurement gives.
    pub counts: [i32; 3],
    /// The OK bits that a built-in self test sets.
    pub bist_ok: u8,
    /// False if the part reads BIST with STE clear after the test.
    pub bist_keeps_ste: bool,
    /// The time from the write of POLL to the end of the built-in self test, in ns.
    pub bist_duration_ns: u64,
    /// The scale of the update interval of continuous mode, in percent.
    pub interval_percent: u64,
    /// Bits 0 to 6 of STATUS, which the part leaves indeterminate.
    pub status_noise: u8,
    /// A register that reads a fixed value, whatever the host wrote.
    pub stuck: Vec<(u8, u8)>,
    /// The number of the transaction that fails with a bus error, counted from 1.
    pub fail_transaction: Option<usize>,
    /// The number of measurements that continuous mode finished so far.
    pub measurements: usize,
    /// The number of transactions so far.
    pub transactions: usize,
    /// The bytes on the wire so far, the address byte of each operation included.
    pub wire_bytes: usize,
    /// Each write transaction, in order.
    pub writes: Vec<Write>,
    /// Each read, in order.
    pub reads: Vec<Read>,
    /// The waits that the driver asked for, in ns.
    pub waits_ns: Vec<u32>,
    /// Each action that the manual forbids.
    pub violations: Vec<String>,
}

impl State {
    fn power_up() -> Self {
        let mut part = Self {
            regs: [0; REGISTER_SPACE],
            drdy: false,
            pending: None,
            next_sample_ns: None,
            pointer: None,
            now_ns: 0,
            continuous: false,
            counts: [0; 3],
            bist_ok: BIST_OK_MASK,
            bist_keeps_ste: true,
            bist_duration_ns: 5_000_000,
            interval_percent: PERCENT,
            status_noise: 0,
            stuck: Vec::new(),
            fail_transaction: None,
            measurements: 0,
            transactions: 0,
            wire_bytes: 0,
            writes: Vec::new(),
            reads: Vec::new(),
            waits_ns: Vec::new(),
            violations: Vec::new(),
        };
        part.reset_registers();
        part
    }

    fn reset_registers(&mut self) {
        self.regs = [0; REGISTER_SPACE];
        for axis in 0..3u8 {
            let reg = usize::from(REG_CCX + 2 * axis);
            self.regs[reg + 1] = 0xC8;
        }
        self.regs[usize::from(REG_TMRC)] = TMRC_DEFAULT;
        self.regs[usize::from(REG_HSHAKE)] = POWER_UP_HSHAKE;
        self.regs[usize::from(REG_REVID)] = MODEL_REVID;
        self.drdy = false;
        self.pending = None;
        self.next_sample_ns = None;
        self.continuous = false;
    }

    /// Reset the part as a power cycle does.
    pub fn power_cycle(&mut self) {
        self.reset_registers();
    }

    /// Give a register as the host last wrote it, with no side effect.
    pub fn register(&self, reg: u8) -> u8 {
        self.regs[usize::from(reg)]
    }

    /// Set a register directly, as a fault of the part does.
    pub fn force_register(&mut self, reg: u8, value: u8) {
        self.regs[usize::from(reg)] = value;
    }

    /// Set the HSHAKE register that the part gives.
    pub fn set_handshake(&mut self, value: u8) {
        self.regs[usize::from(REG_HSHAKE)] = value;
    }

    /// Set the REVID register that the part gives.
    pub fn set_revid(&mut self, value: u8) {
        self.regs[usize::from(REG_REVID)] = value;
    }

    fn latch_measurement(&mut self) {
        for (axis, counts) in self.counts.into_iter().enumerate() {
            let [_, b2, b1, b0] = counts.to_be_bytes();
            let first = usize::from(REG_MX) + axis * RESULT_LEN;
            self.regs[first..first + RESULT_LEN].copy_from_slice(&[b2, b1, b0]);
        }
        self.drdy = true;
    }

    /// Advance the clock, and run each measurement that ends in the time.
    pub fn advance_ns(&mut self, ns: u64) {
        let target = self.now_ns + ns;
        while let Some(end_ns) = self.next_event_ns().filter(|end| *end <= target) {
            self.now_ns = end_ns;
            self.run_event();
        }
        self.now_ns = target;
    }

    fn next_event_ns(&self) -> Option<u64> {
        let pending = self.pending.map(|p| p.end_ns);
        match (pending, self.next_sample_ns) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    fn run_event(&mut self) {
        if let Some(pending) = self.pending.filter(|p| p.end_ns <= self.now_ns) {
            self.pending = None;
            self.finish_poll(pending.bist);
            return;
        }
        self.latch_measurement();
        self.measurements += 1;
        self.next_sample_ns = Some(self.now_ns + self.update_interval_ns());
    }

    fn finish_poll(&mut self, bist: bool) {
        if bist {
            let ste = if self.bist_keeps_ste { BIST_STE } else { 0 };
            self.regs[usize::from(REG_BIST)] =
                ste | self.bist_ok | (self.regs[usize::from(REG_BIST)] & !BIST_OK_MASK & !BIST_STE);
        }
        self.drdy = true;
    }

    /// The time between two measurements of continuous mode, in ns.
    pub fn update_interval_ns(&self) -> u64 {
        let tmrc = self.regs[usize::from(REG_TMRC)];
        let index = usize::from(tmrc.saturating_sub(FIRST_TMRC_ENTRY));
        let requested = TMRC_INTERVALS_NS.get(index).copied().unwrap_or(0);
        let cycle_count = self.cycle_counts().into_iter().max().unwrap_or(0);
        let floor = u64::from(cycle_count) * MEASUREMENT_NS_PER_COUNT;
        requested.max(floor) * self.interval_percent / PERCENT
    }

    fn cycle_counts(&self) -> [u16; 3] {
        let word = |reg: u8| {
            let msb = self.regs[usize::from(reg)];
            let lsb = self.regs[usize::from(reg + 1)];
            u16::from_be_bytes([msb, lsb])
        };
        [word(REG_CCX), word(REG_CCX + 2), word(REG_CCX + 4)]
    }

    fn refuse(&mut self, why: String) -> Result<(), ErrorKind> {
        self.violations.push(why);
        Err(ErrorKind::NoAcknowledge(NoAcknowledgeSource::Data))
    }

    fn write_register(&mut self, reg: u8, value: u8) -> Result<(), ErrorKind> {
        match reg {
            REG_POLL => self.write_poll(value),
            REG_CMM => self.write_cmm(value),
            REG_CCX..=LAST_CYCLE_COUNT_REG => self.store(reg, value),
            REG_TMRC => self.write_tmrc(value),
            REG_BIST => self.write_bist(value),
            REG_HSHAKE => self.store(reg, value & HSHAKE_WRITABLE),
            _ => self.refuse(format!("write of {value:#04x} to register {reg:#04x}")),
        }
    }

    fn store(&mut self, reg: u8, value: u8) -> Result<(), ErrorKind> {
        self.regs[usize::from(reg)] = value;
        Ok(())
    }

    fn write_poll(&mut self, value: u8) -> Result<(), ErrorKind> {
        if value & POLL_RESERVED != 0 {
            return self.refuse(format!("POLL write {value:#04x} sets a reserved bit"));
        }
        if self.continuous {
            return self.refuse(format!("POLL write {value:#04x} in continuous mode"));
        }
        if value == 0 {
            self.pending = None;
            return Ok(());
        }
        let bist = self.regs[usize::from(REG_BIST)] & BIST_STE != 0 && value == POLL_3_AXES;
        let duration = if bist {
            self.bist_duration_ns
        } else {
            SINGLE_MEASUREMENT_NS
        };
        self.pending = Some(Pending {
            end_ns: self.now_ns + duration,
            bist,
        });
        Ok(())
    }

    fn write_cmm(&mut self, value: u8) -> Result<(), ErrorKind> {
        if value & CMM_RESERVED != 0 {
            return self.refuse(format!("CMM write {value:#04x} sets a reserved bit"));
        }
        let starts = value & CMM_START != 0;
        if starts && value & (CMM_CMX | CMM_CMY | CMM_CMZ) == 0 {
            return self.refuse("CMM start with no axis".to_string());
        }
        self.regs[usize::from(REG_CMM)] = value;
        self.continuous = starts;
        self.next_sample_ns = None;
        if starts {
            self.next_sample_ns = Some(self.now_ns + self.update_interval_ns());
        }
        Ok(())
    }

    fn write_tmrc(&mut self, value: u8) -> Result<(), ErrorKind> {
        let known = value >= FIRST_TMRC_ENTRY && value & TMRC_BASE == TMRC_BASE;
        if !known {
            return self.refuse(format!("TMRC write {value:#04x} is not in table 5-4"));
        }
        self.continuous = false;
        self.next_sample_ns = None;
        self.store(REG_TMRC, value)
    }

    fn write_bist(&mut self, value: u8) -> Result<(), ErrorKind> {
        if value & BIST_READ_ONLY != 0 {
            return self.refuse(format!("BIST write {value:#04x} sets a read-only bit"));
        }
        self.store(REG_BIST, value)
    }

    fn read_register(&self, reg: u8) -> Option<u8> {
        let value = match reg {
            REG_STATUS => (u8::from(self.drdy) * STATUS_DRDY) | (self.status_noise & !STATUS_DRDY),
            _ => self.regs[usize::from(reg)],
        };
        let readable = matches!(
            reg,
            REG_POLL | REG_CMM | REG_CCX..=LAST_CYCLE_COUNT_REG | REG_TMRC
        ) || matches!(reg, REG_MX..=LAST_RESULT_REG | REG_BIST..=REG_REVID);
        if !readable {
            return None;
        }
        let stuck = self.stuck.iter().find(|(r, _)| *r == reg).map(|(_, v)| *v);
        Some(stuck.unwrap_or(value))
    }

    fn read_into(&mut self, start: u8, out: &mut [u8]) -> Result<(), ErrorKind> {
        let ready = self.drdy;
        let mut touched_results = false;
        for (offset, byte) in out.iter_mut().enumerate() {
            let reg = start.wrapping_add(offset as u8);
            touched_results |= (REG_MX..=LAST_RESULT_REG).contains(&reg);
            if reg == REG_CMM {
                self.violations
                    .push("read of CMM ends continuous mode".to_string());
                self.continuous = false;
                self.next_sample_ns = None;
            }
            match self.read_register(reg) {
                Some(value) => *byte = value,
                None => return self.refuse(format!("read of register {reg:#04x}")),
            }
        }
        if touched_results && !ready {
            return self.refuse("read of the results while DRDY is clear".to_string());
        }
        if touched_results && self.regs[usize::from(REG_HSHAKE)] & HSHAKE_DRC1 != 0 {
            self.drdy = false;
        }
        self.reads.push(Read {
            reg: start,
            len: out.len(),
        });
        Ok(())
    }

    fn run(&mut self, operations: &mut [Operation<'_>]) -> Result<(), ErrorKind> {
        for operation in operations {
            match operation {
                Operation::Write(bytes) => {
                    self.wire_bytes += 1 + bytes.len();
                    self.run_write(bytes)?;
                }
                Operation::Read(out) => {
                    self.wire_bytes += 1 + out.len();
                    self.run_read(out)?;
                }
            }
        }
        Ok(())
    }

    fn run_read(&mut self, out: &mut [u8]) -> Result<(), ErrorKind> {
        match self.pointer {
            Some(start) => self.read_into(start, out),
            None => self.refuse("read with no register".to_string()),
        }
    }

    // The manual does not say whether the write of the register number of a read clears DRDY when
    // DRC0 is set. The model clears DRDY only when the write carries data, because a read of STATUS
    // would otherwise never see DRDY.
    fn run_write(&mut self, bytes: &[u8]) -> Result<(), ErrorKind> {
        let Some((&reg, data)) = bytes.split_first() else {
            return self.refuse("write with no register".to_string());
        };
        self.pointer = Some(reg);
        if data.is_empty() {
            return Ok(());
        }
        self.writes.push(Write {
            reg,
            data: data.to_vec(),
        });
        if self.regs[usize::from(REG_HSHAKE)] & HSHAKE_DRC0 != 0 {
            self.drdy = false;
        }
        for (offset, value) in data.iter().enumerate() {
            self.write_register(reg.wrapping_add(offset as u8), *value)?;
        }
        Ok(())
    }
}

/// The part on a bus. A clone is a second handle on the same part, so a test can keep one while the
/// driver owns the other.
#[derive(Clone)]
pub struct Part(Rc<RefCell<State>>);

impl Part {
    /// A part in the power-up state.
    pub fn new() -> Self {
        Self(Rc::new(RefCell::new(State::power_up())))
    }

    /// The state of the part.
    pub fn state(&self) -> RefMut<'_, State> {
        self.0.borrow_mut()
    }

    /// A delay that advances the clock of this part.
    pub fn delay(&self) -> Delay {
        Delay(self.clone())
    }
}

impl ErrorType for Part {
    type Error = ErrorKind;
}

impl I2c for Part {
    fn transaction(
        &mut self,
        address: u8,
        operations: &mut [Operation<'_>],
    ) -> Result<(), ErrorKind> {
        let mut state = self.0.borrow_mut();
        state.transactions += 1;
        if address != ADDRESS {
            return Err(ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address));
        }
        if state.fail_transaction == Some(state.transactions) {
            return Err(ErrorKind::Bus);
        }
        state.run(operations)
    }
}

/// A delay that records each wait and advances the clock of the part.
pub struct Delay(Part);

impl DelayNs for Delay {
    fn delay_ns(&mut self, ns: u32) {
        let mut state = self.0.state();
        state.waits_ns.push(ns);
        state.advance_ns(u64::from(ns));
    }
}
