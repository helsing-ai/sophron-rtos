// @relation(SPH-DRV-STM32L4-001, SPH-DRV-STM32L4-003, SPH-DRV-STM32L4-004, SPH-DRV-STM32L4-006, SPH-DRV-STM32L4-007, SPH-DRV-STM32L4-008, SPH-DRV-STM32L4-009, SPH-DRV-STM32L4-010, SPH-DRV-STM32L4-011, SPH-DRV-STM32L4-012, SPH-DRV-STM32L4-013, SPH-DRV-STM32L4-015, SPH-DRV-STM32L4-016, SPH-DRV-STM32L4-018, SPH-DRV-STM32L4-019, SPH-DRV-STM32L4-020, SPH-DRV-STM32L4-021, SPH-DRV-STM32L4-022, SPH-DRV-STM32L4-005, scope=file, role=Implements)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The driver of one bxCAN controller.
//!
//! The source of each fact is RM0394 Rev 5, chapter 45. A page number is a page of that manual.

use crate::frame::{Filter, Frame};
use crate::regs::{
    BANK0, BTR, BTR_FIELDS, ESR, ESR_BOFF, ESR_EPVF, ESR_EWGF, ESR_LEC_MASK, ESR_LEC_SHIFT,
    ESR_LEC_SOFTWARE, ESR_REC_SHIFT, ESR_TEC_SHIFT, F0R1, F0R2, FA1R, FFA1R, FILTER_BITS, FM1R,
    FMR, FMR_FINIT, FMR_RESERVED, FS1R, ID_TXRQ, IER, IER_ALL, IER_FMPIE0, MAILBOX_STRIDE,
    MAILBOXES, MCR, MCR_CONTROL, MCR_INRQ, MCR_OPTIONS, MCR_SLEEP, MSR, MSR_INAK, MSR_MODE, RDH0R,
    RDL0R, RDT0R, RF0R, RF0R_FMP, RF0R_FOVR, RF0R_FULL, RF0R_RFOM, RI0R, TI0R, TSR, TSR_ABRQ_ALL,
    TSR_CODE_MASK, TSR_CODE_SHIFT, TSR_TME_ALL, TSR_TME0,
};
use crate::timing::BitTiming;

/// The number of reads after which a wait ends with [`Error::Timeout`] (SPH-DRV-STM32L4-007).
///
/// The longest wait is the entry into initialisation mode, which comes at the end of the current
/// transfer (section 45.4.1, page 1501). A frame of 160 bits at 125 kbit/s takes 1.28 ms, and
/// [`BitTiming::compute`] refuses a lower bit rate. One read of a register and its test take at
/// least four cycles of the 80 MHz core, 50 ns, so the bound lasts at least 5 ms.
pub const MAX_POLLS: u32 = 100_000;

/// The stages of receive FIFO 0 (section 45.7.3, page 1507).
pub const FIFO_DEPTH: u32 = 3;

/// The bits of CAN_MCR that the configuration states. INRQ and SLEEP follow the mode.
const MCR_OPTION_BITS: u32 = MCR_CONTROL & !(MCR_INRQ | MCR_SLEEP);

/// The registers that the driver reads back, with the mask of the read-back.
const CHECKED: usize = 10;

/// The reads of the read-back: one for each register of [`CHECKED`].
const CHECK_READS: u64 = 10;

/// Word access to the registers of one bxCAN, at offsets from its base address.
///
/// The task that owns the controller implements it for the handle of its peripheral region, so
/// the driver holds no `unsafe` code. The host tests give a model of the controller.
pub trait Registers {
    /// Reads the word at `offset`.
    fn read(&mut self, offset: u32) -> u32;
    /// Writes the word at `offset`.
    fn write(&mut self, offset: u32, value: u32);
}

/// An error of the driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// CAN_BTR cannot hold the bit timing, the sample point is outside 75 % to 87.5 %, or the jump
    /// width is not smaller than BS2 (SPH-DRV-STM32L4-003).
    Timing,
    /// The filter identifier or mask has a bit set above bit 28 (SPH-DRV-STM32L4-003).
    Filter,
    /// A status did not arrive within [`MAX_POLLS`] reads (SPH-DRV-STM32L4-007).
    Timeout,
    /// A value read back differs from the configuration (SPH-DRV-STM32L4-006).
    Configuration,
    /// The controller is not in normal mode: CAN_MSR.INAK or CAN_MSR.SLAK reads 1
    /// (SPH-DRV-STM32L4-021).
    Offline,
    /// No transmit mailbox is empty (SPH-DRV-STM32L4-016).
    Full,
    /// The controller gave a value that its configuration excludes: a mailbox number of 3, or a
    /// standard frame or a remote frame in receive FIFO 0 (SPH-DRV-STM32L4-015).
    Controller,
    /// A restart was asked while the controller is in normal mode (SPH-DRV-STM32L4-020).
    OnBus,
}

/// The configuration of the controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// The bit timing, from [`BitTiming::compute`].
    pub timing: BitTiming,
    /// The receive filter of filter bank 0.
    pub filter: Filter,
    /// True to raise the FIFO 0 interrupt while FIFO 0 holds a frame (CAN_IER.FMPIE0), so that the
    /// owner wakes on a received frame (SPH-DRV-STM32L4-022).
    pub wake_on_receive: bool,
}

/// The error state of the controller (SPH-DRV-STM32L4-013, SPH-DRV-STM32L4-018).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Health {
    /// CAN_ESR.TEC: the low byte of the 9-bit transmit error counter. In the bus-off state the
    /// counter is above 255, and the byte holds the rest.
    pub transmit_errors: u8,
    /// CAN_ESR.REC: the receive error counter.
    pub receive_errors: u8,
    /// CAN_ESR.EWGF: an error counter reached the warning level of 96.
    pub warning: bool,
    /// CAN_ESR.EPVF: an error counter is above 127; the controller is error passive.
    pub passive: bool,
    /// CAN_ESR.BOFF: the controller is in the bus-off state.
    pub bus_off: bool,
    /// CAN_ESR.LEC: the code of the last error since the previous report. 0 is a transfer with no
    /// error, 1 to 6 an error (page 1527), and 7 no transfer and no error.
    pub last_error: u8,
    /// CAN_RF0R.FOVR0: receive FIFO 0 lost a frame since the previous report.
    pub overrun: bool,
    /// The controller is off the bus: CAN_MSR.INAK or CAN_MSR.SLAK reads 1.
    pub offline: bool,
}

/// An operation of the driver, for [`max_reads`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    /// [`Bxcan::start`].
    Start,
    /// [`Bxcan::recover`].
    Recover,
    /// [`Bxcan::transmit`].
    Transmit,
    /// [`Bxcan::receive`].
    Receive,
    /// [`Bxcan::health`].
    Health,
    /// [`Bxcan::is_normal`].
    IsNormal,
}

/// Gives the most register reads of an operation (SPH-DRV-STM32L4-007).
pub fn max_reads(operation: Operation) -> u64 {
    let (waits, fixed) = operation_reads(operation);
    u64::from(MAX_POLLS)
        .saturating_mul(waits)
        .saturating_add(fixed)
}

/// Gives the waits and the other reads of an operation. A wait reads at most [`MAX_POLLS`] times.
fn operation_reads(operation: Operation) -> (u64, u64) {
    // Waits: the entry into initialisation mode, the abort of the mailboxes, a release of each
    // stage of the FIFO, the exit into normal mode, and the entry after an error. Other reads:
    // CAN_MCR before each of the two entries, CAN_RF0R before each release, and the read-back.
    let waits = u64::from(FIFO_DEPTH).saturating_add(4);
    let fixed = u64::from(FIFO_DEPTH)
        .saturating_add(CHECK_READS)
        .saturating_add(2);
    if let Operation::Start = operation {
        return (waits, fixed);
    }
    if let Operation::Recover = operation {
        // And CAN_MSR, which tells whether the controller is in normal mode.
        return (waits, fixed.saturating_add(1));
    }
    if let Operation::Transmit = operation {
        return (0, 2);
    }
    if let Operation::Receive = operation {
        return (1, 5);
    }
    if let Operation::Health = operation {
        return (0, 3);
    }
    (0, 1)
}

/// The register values of a configuration, which `start` computes before any register access.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Plan {
    btr: u32,
    filter_id: u32,
    filter_mask: u32,
    ier: u32,
}

/// Gives the plan of a configuration, or the error that refuses it (SPH-DRV-STM32L4-003).
fn plan(config: &Config) -> Result<Plan, Error> {
    let Some(btr) = config.timing.btr() else {
        return Err(Error::Timing);
    };
    let Some((filter_id, filter_mask)) = config.filter.registers() else {
        return Err(Error::Filter);
    };
    let ier = if config.wake_on_receive {
        IER_FMPIE0
    } else {
        0
    };
    Ok(Plan {
        btr,
        filter_id,
        filter_mask,
        ier,
    })
}

/// One started controller. The value holds no register access: each operation takes the
/// registers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bxcan {
    plan: Plan,
}

impl Bxcan {
    /// Configures the controller and puts it on the bus (SPH-DRV-STM32L4-004, SPH-DRV-STM32L4-006,
    /// SPH-DRV-STM32L4-009).
    ///
    /// A configuration that the registers cannot hold is refused with no register access
    /// (SPH-DRV-STM32L4-003). After an error of a later step, CAN_MCR.INRQ is 1
    /// (SPH-DRV-STM32L4-008).
    pub fn start<R: Registers>(registers: &mut R, config: &Config) -> Result<Bxcan, Error> {
        let planned = plan(config);
        let Ok(plan) = planned else {
            return Err(planned.err().unwrap_or(Error::Configuration));
        };
        let bxcan = Bxcan { plan };
        if let Err(error) = bxcan.configure(registers) {
            bxcan.off_bus(registers);
            return Err(error);
        }
        Ok(bxcan)
    }

    /// Puts a controller that is off the bus back on the bus with the configuration of `start`
    /// (SPH-DRV-STM32L4-019). Refuses with [`Error::OnBus`] while the controller is in normal mode,
    /// so that a restart cannot stop the bus-off recovery of the hardware (SPH-DRV-STM32L4-020).
    /// After an error, CAN_MCR.INRQ is 1 (SPH-DRV-STM32L4-008).
    pub fn recover<R: Registers>(&self, registers: &mut R) -> Result<(), Error> {
        if self.is_normal(registers) {
            return Err(Error::OnBus);
        }
        if let Err(error) = self.configure(registers) {
            self.off_bus(registers);
            return Err(error);
        }
        Ok(())
    }

    /// Tells whether the controller is in normal mode: CAN_MSR.INAK and CAN_MSR.SLAK both read 0
    /// (SPH-DRV-STM32L4-021). An owner that drives the silent pin of a transceiver releases it only
    /// after this gives true.
    pub fn is_normal<R: Registers>(&self, registers: &mut R) -> bool {
        registers.read(MSR) & MSR_MODE == 0
    }

    /// Writes a frame into the next empty transmit mailbox and requests its transmission
    /// (SPH-DRV-STM32L4-016, SPH-DRV-STM32L4-017). With CAN_MCR.TXFP = 1 the mailboxes send in the
    /// order of the requests. Gives [`Error::Full`] when no mailbox is empty; the owner keeps the
    /// frame and gives it again later, so that the order stays.
    pub fn transmit<R: Registers>(&self, registers: &mut R, frame: &Frame) -> Result<(), Error> {
        if !self.is_normal(registers) {
            return Err(Error::Offline);
        }
        let status = registers.read(TSR);
        let code = (status >> TSR_CODE_SHIFT) & TSR_CODE_MASK;
        if code >= MAILBOXES {
            return Err(Error::Controller);
        }
        let empty = TSR_TME0.checked_shl(code).unwrap_or(0);
        if status & empty == 0 {
            return Err(Error::Full);
        }
        let mailbox = TI0R.saturating_add(code.saturating_mul(MAILBOX_STRIDE));
        let (low, high) = frame.data_words();
        registers.write(mailbox.saturating_add(4), frame.length_word());
        registers.write(mailbox.saturating_add(8), low);
        registers.write(mailbox.saturating_add(12), high);
        // The identifier register holds TXRQ, so it comes last: the mailbox is complete when the
        // request is set (section 45.7.1, page 1505).
        registers.write(mailbox, frame.identifier_word() | ID_TXRQ);
        Ok(())
    }

    /// Gives the oldest frame of receive FIFO 0 and releases the output mailbox, or `None` when the
    /// FIFO is empty (SPH-DRV-STM32L4-011, SPH-DRV-STM32L4-014). A standard frame or a remote frame
    /// is released and gives [`Error::Controller`] (SPH-DRV-STM32L4-015).
    pub fn receive<R: Registers>(&self, registers: &mut R) -> Result<Option<Frame>, Error> {
        if registers.read(RF0R) & RF0R_FMP == 0 {
            return Ok(None);
        }
        let identifier = registers.read(RI0R);
        let length = registers.read(RDT0R);
        let low = registers.read(RDL0R);
        let high = registers.read(RDH0R);
        let released = release(registers);
        let frame = Frame::from_mailbox(identifier, length, low, high);
        if let Err(error) = released {
            return Err(error);
        }
        let Some(frame) = frame else {
            return Err(Error::Controller);
        };
        Ok(Some(frame))
    }

    /// Reads the error state and clears the flags that it reports, so that the next report holds
    /// only new events (SPH-DRV-STM32L4-013, SPH-DRV-STM32L4-018): it clears CAN_RF0R.FOVR0, and
    /// sets CAN_ESR.LEC to 7, the code that only software sets. No other function of the driver
    /// reads CAN_ESR.
    ///
    /// The hardware can write a new code to LEC between the read and the write of 7, and the report
    /// then loses that code. The counters and the state flags are not affected.
    pub fn health<R: Registers>(&self, registers: &mut R) -> Health {
        let status = registers.read(ESR);
        let fifo = registers.read(RF0R);
        let mode = registers.read(MSR);
        let overrun = fifo & RF0R_FOVR != 0;
        if overrun {
            registers.write(RF0R, RF0R_FOVR);
        }
        let last_error = byte_of(status >> ESR_LEC_SHIFT) & 0b111;
        if u32::from(last_error) != ESR_LEC_MASK {
            registers.write(ESR, ESR_LEC_SOFTWARE);
        }
        Health {
            transmit_errors: byte_of(status >> ESR_TEC_SHIFT),
            receive_errors: byte_of(status >> ESR_REC_SHIFT),
            warning: status & ESR_EWGF != 0,
            passive: status & ESR_EPVF != 0,
            bus_off: status & ESR_BOFF != 0,
            last_error,
            overrun,
            offline: mode & MSR_MODE != 0,
        }
    }

    /// The steps of `start` and `recover` after the check of the configuration.
    fn configure<R: Registers>(&self, registers: &mut R) -> Result<(), Error> {
        if let Err(error) = enter(registers) {
            return Err(error);
        }
        if let Err(error) = clear(registers) {
            return Err(error);
        }
        self.write_configuration(registers);
        if let Err(error) = self.check_configuration(registers) {
            return Err(error);
        }
        leave(registers)
    }

    /// Writes the options, the interrupt enables, the bit timing and the filter, in initialisation
    /// mode (SPH-DRV-STM32L4-004, SPH-DRV-STM32L4-022, SPH-DRV-STM32L4-005). Filter bank 0 is the
    /// only active bank: 32-bit scale, mask mode, FIFO 0 (SPH-DRV-STM32L4-010).
    fn write_configuration<R: Registers>(&self, registers: &mut R) {
        registers.write(MCR, MCR_INRQ | MCR_OPTIONS);
        registers.write(IER, self.plan.ier);
        registers.write(BTR, self.plan.btr);
        registers.write(FMR, FMR_RESERVED | FMR_FINIT);
        registers.write(FA1R, 0);
        registers.write(FM1R, 0);
        registers.write(FS1R, BANK0);
        registers.write(FFA1R, 0);
        registers.write(F0R1, self.plan.filter_id);
        registers.write(F0R2, self.plan.filter_mask);
        registers.write(FA1R, BANK0);
        // While FINIT is 1 the controller receives no frame (section 45.4.1, page 1502).
        registers.write(FMR, FMR_RESERVED);
    }

    /// Gives each register that the driver reads back, with the mask of the read-back and the
    /// value of the configuration.
    fn checked(&self) -> [(u32, u32, u32); CHECKED] {
        [
            (MCR, MCR_OPTION_BITS, MCR_OPTIONS),
            (IER, IER_ALL, self.plan.ier),
            (BTR, BTR_FIELDS, self.plan.btr),
            (FMR, FMR_FINIT, 0),
            (FM1R, FILTER_BITS, 0),
            (FS1R, FILTER_BITS, BANK0),
            (FFA1R, FILTER_BITS, 0),
            (FA1R, FILTER_BITS, BANK0),
            (F0R1, u32::MAX, self.plan.filter_id),
            (F0R2, u32::MAX, self.plan.filter_mask),
        ]
    }

    /// Reads back each value that the configuration wrote, in initialisation mode, and gives
    /// [`Error::Configuration`] when one differs (SPH-DRV-STM32L4-006).
    fn check_configuration<R: Registers>(&self, registers: &mut R) -> Result<(), Error> {
        let mut equal = true;
        for (offset, mask, value) in self.checked() {
            equal &= registers.read(offset) & mask == value;
        }
        if !equal {
            return Err(Error::Configuration);
        }
        Ok(())
    }

    /// Takes the controller off the bus: CAN_MCR.INRQ = 1, then a bounded wait for INAK
    /// (SPH-DRV-STM32L4-008). INRQ stays 1 when the wait ends, so the controller enters
    /// initialisation mode at the end of the current transfer.
    fn off_bus<R: Registers>(&self, registers: &mut R) {
        request_initialisation(registers);
        let _ = wait(registers, MSR, MSR_INAK, MSR_INAK);
    }
}

/// Requests initialisation mode with SLEEP at 0, and waits until INAK reads 1 and SLAK reads 0
/// (section 45.4.1 and section 45.4.3, pages 1501 and 1502). The other bits of CAN_MCR keep the
/// value that they read, so that no option changes outside initialisation mode
/// (SPH-DRV-STM32L4-004).
fn enter<R: Registers>(registers: &mut R) -> Result<(), Error> {
    request_initialisation(registers);
    if !wait(registers, MSR, MSR_MODE, MSR_INAK) {
        return Err(Error::Timeout);
    }
    Ok(())
}

/// Sets CAN_MCR.INRQ and clears CAN_MCR.SLEEP, and keeps each other control bit of CAN_MCR. The
/// reserved bits and RESET are written as 0, their reset value (page 1519), so the write starts no
/// master reset.
fn request_initialisation<R: Registers>(registers: &mut R) {
    let control = registers.read(MCR) & MCR_CONTROL;
    registers.write(MCR, (control | MCR_INRQ) & !MCR_SLEEP);
}

/// Aborts each pending transmit mailbox, releases each frame of receive FIFO 0 and clears its
/// flags, so that no frame of an earlier user of the controller goes out or comes in
/// (SPH-DRV-STM32L4-009). In initialisation mode no transfer runs, so an abort is immediate
/// (section 45.7.1, page 1506).
fn clear<R: Registers>(registers: &mut R) -> Result<(), Error> {
    registers.write(TSR, TSR_ABRQ_ALL);
    if !wait(registers, TSR, TSR_TME_ALL, TSR_TME_ALL) {
        return Err(Error::Timeout);
    }
    for _ in 0..FIFO_DEPTH {
        if registers.read(RF0R) & RF0R_FMP == 0 {
            break;
        }
        if let Err(error) = release(registers) {
            return Err(error);
        }
    }
    registers.write(RF0R, RF0R_FOVR | RF0R_FULL);
    Ok(())
}

/// Requests normal mode with the options of the configuration, and waits until INAK and SLAK read
/// 0. The controller first waits for 11 consecutive recessive bits on CANRX (section 45.4.2, page
/// 1502).
fn leave<R: Registers>(registers: &mut R) -> Result<(), Error> {
    registers.write(MCR, MCR_OPTIONS);
    if !wait(registers, MSR, MSR_MODE, 0) {
        return Err(Error::Timeout);
    }
    Ok(())
}

/// Releases the output mailbox of receive FIFO 0, and waits until the hardware clears RFOM0, so
/// that the next read sees the next frame (CAN_RF0R, page 1524).
fn release<R: Registers>(registers: &mut R) -> Result<(), Error> {
    registers.write(RF0R, RF0R_RFOM);
    if !wait(registers, RF0R, RF0R_RFOM, 0) {
        return Err(Error::Timeout);
    }
    Ok(())
}

/// Waits until the bits `mask` of the register at `offset` hold `value`, for at most [`MAX_POLLS`]
/// reads (SPH-DRV-STM32L4-007).
fn wait<R: Registers>(registers: &mut R, offset: u32, mask: u32, value: u32) -> bool {
    for _ in 0..MAX_POLLS {
        if registers.read(offset) & mask == value {
            return true;
        }
    }
    false
}

/// Gives the low byte of a word.
fn byte_of(word: u32) -> u8 {
    u8::try_from(word & 0xFF).unwrap_or(0)
}
