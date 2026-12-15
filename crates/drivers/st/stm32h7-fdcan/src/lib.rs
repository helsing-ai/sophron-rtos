// @relation(SPH-PORT-030, SPH-PORT-039, SPH-DRV-STM32H7-035, SPH-DRV-STM32H7-036, SPH-DRV-STM32H7-037, SPH-DRV-STM32H7-038, SPH-DRV-STM32H7-039, SPH-DRV-STM32H7-040, SPH-DRV-STM32H7-041, SPH-DRV-STM32H7-042, SPH-DRV-STM32H7-043, SPH-DRV-STM32H7-044, SPH-DRV-STM32H7-045, SPH-DRV-STM32H7-046, SPH-DRV-STM32H7-047, SPH-DRV-STM32H7-048, SPH-DRV-STM32H7-049, SPH-DRV-STM32H7-050, SPH-DRV-STM32H7-051, SPH-DRV-STM32H7-052, SPH-DRV-STM32H7-053, SPH-DRV-STM32H7-054, SPH-DRV-STM32H7-055, SPH-DRV-STM32H7-056, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Driver of the FDCAN1 and FDCAN2 controllers of the STM32H7 family (SPH-DRV-STM32H7-035): classic
//! CAN and CAN FD frames with 11-bit and 29-bit identifiers, through the message RAM that both
//! controllers share.
//!
//! The crate is a Safety crate with the target of support level 2. Its support level is 1: its
//! internal loopback self-test ran on a NUCLEO-H753ZI, with no transceiver.
//!
//! # Use
//!
//! One task owns the whole FDCAN block: both controllers, the clock calibration unit and the message
//! RAM share one clock bit and one reset bit, and each controller is a bus master into the shared
//! message RAM, which the memory protection unit cannot split.
//!
//! - Implement [`Registers`] for the FDCAN block, at offsets from its base 0x4000_A000. The `task`
//!   feature implements it for the peripheral handle of the task (SPH-PORT-042), so the driver holds
//!   no `unsafe` code. The host tests give a model of the block.
//! - Compute the bit timing with [`BitTiming::nominal`] and [`BitTiming::data`] from the kernel
//!   clock, which the chip layer gives.
//! - Call [`Fdcan::start`] for each instance with a [`Config`]. A value holds no register access: each
//!   operation takes the registers, so one task drives both instances through one handle.
//! - Call [`Fdcan::transmit`], [`Fdcan::receive`] and [`Fdcan::health`] in the period of the task.
//!
//! # Rules
//!
//! - `start` refuses a configuration that the registers or the message RAM range cannot hold, before
//!   any register access. It writes the configuration only while CCCR.INIT and CCCR.CCE read 1, reads
//!   each value back, and clears INIT only when each value is equal.
//! - The node transmits through a Tx FIFO with no dedicated Tx buffer (ES0392, section 2.24.4), and
//!   receives through Rx FIFO 0 in blocking mode. Each frame that matches no filter, and each remote
//!   frame, is rejected.
//! - EFBI, DAR and CSR stay 0 (ES0392, sections 2.24.3 and 2.24.5).
//! - A bus-off sets INIT. Only [`Fdcan::recover`] clears it again.
//! - Each wait for a status ends after [`MAX_POLLS`] reads with [`Error::Timeout`]. [`max_reads`] gives
//!   the most register reads of each operation.
//! - When `start`, `self_test` or `recover` ends with an error after its first register write, the
//!   node is off the bus: INIT is 1, and CCE, TEST and MON are 0.
//! - The transmitter delay compensation is off. A data phase whose sample point comes after the loop
//!   delay of the transceiver needs none.
//!
//! # Features
//!
//! - `task`: implements [`Registers`] for the peripheral handle of the `hs-sophron-task-rt` crate
//!   (SPH-PORT-042).
//!
//! # Requirements
//!
//! SPH-PORT-030, SPH-PORT-039, SPH-DRV-STM32H7-035 to SPH-DRV-STM32H7-055.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::float_arithmetic,
    clippy::integer_division,
    clippy::large_stack_arrays,
    clippy::mem_forget,
    clippy::string_slice
)]

/// The offset of the registers of FDCAN1 from the base of the block.
pub const FDCAN1: u32 = 0x000;
/// The offset of the registers of FDCAN2 from the base of the block.
pub const FDCAN2: u32 = 0x400;
/// The offset of the message RAM from the base of the block (RM0433, table 8).
pub const MESSAGE_RAM: u32 = 0xC00;
/// The words of the message RAM (RM0433, section 56.4.3).
pub const MESSAGE_RAM_WORDS: u32 = 2560;

/// The offset of FDCAN_DBTP in the registers of an instance.
pub const DBTP: u32 = 0x00C;
/// The offset of FDCAN_TEST.
pub const TEST: u32 = 0x010;
/// The offset of FDCAN_RWD.
pub const RWD: u32 = 0x014;
/// The offset of FDCAN_CCCR.
pub const CCCR: u32 = 0x018;
/// The offset of FDCAN_NBTP.
pub const NBTP: u32 = 0x01C;
/// The offset of FDCAN_ECR.
pub const ECR: u32 = 0x040;
/// The offset of FDCAN_PSR.
pub const PSR: u32 = 0x044;
/// The offset of FDCAN_TDCR.
pub const TDCR: u32 = 0x048;
/// The offset of FDCAN_IR.
pub const IR: u32 = 0x050;
/// The offset of FDCAN_IE.
pub const IE: u32 = 0x054;
/// The offset of FDCAN_ILS.
pub const ILS: u32 = 0x058;
/// The offset of FDCAN_ILE.
pub const ILE: u32 = 0x05C;
/// The offset of FDCAN_GFC.
pub const GFC: u32 = 0x080;
/// The offset of FDCAN_SIDFC.
pub const SIDFC: u32 = 0x084;
/// The offset of FDCAN_XIDFC.
pub const XIDFC: u32 = 0x088;
/// The offset of FDCAN_XIDAM.
pub const XIDAM: u32 = 0x090;
/// The offset of FDCAN_RXF0C.
pub const RXF0C: u32 = 0x0A0;
/// The offset of FDCAN_RXF0S.
pub const RXF0S: u32 = 0x0A4;
/// The offset of FDCAN_RXF0A.
pub const RXF0A: u32 = 0x0A8;
/// The offset of FDCAN_RXBC.
pub const RXBC: u32 = 0x0AC;
/// The offset of FDCAN_RXF1C.
pub const RXF1C: u32 = 0x0B0;
/// The offset of FDCAN_RXESC.
pub const RXESC: u32 = 0x0BC;
/// The offset of FDCAN_TXBC.
pub const TXBC: u32 = 0x0C0;
/// The offset of FDCAN_TXFQS.
pub const TXFQS: u32 = 0x0C4;
/// The offset of FDCAN_TXESC.
pub const TXESC: u32 = 0x0C8;
/// The offset of FDCAN_TXBAR.
pub const TXBAR: u32 = 0x0D0;
/// The offset of FDCAN_TXBTO.
pub const TXBTO: u32 = 0x0D8;
/// The offset of FDCAN_TXEFC.
pub const TXEFC: u32 = 0x0F0;

/// CCCR.INIT: the node is in initialisation, off the bus.
pub const CCCR_INIT: u32 = 1;
/// CCCR.CCE: the protected configuration registers are writable.
pub const CCCR_CCE: u32 = 1 << 1;
/// CCCR.ASM: restricted operation mode.
pub const CCCR_ASM: u32 = 1 << 2;
/// CCCR.CSR: clock stop request.
pub const CCCR_CSR: u32 = 1 << 4;
/// CCCR.MON: bus monitoring mode.
pub const CCCR_MON: u32 = 1 << 5;
/// CCCR.DAR: automatic retransmission disabled.
pub const CCCR_DAR: u32 = 1 << 6;
/// CCCR.TEST: test mode, which makes FDCAN_TEST writable.
pub const CCCR_TEST: u32 = 1 << 7;
/// CCCR.FDOE: CAN FD operation.
pub const CCCR_FDOE: u32 = 1 << 8;
/// CCCR.BRSE: bit rate switching for transmissions.
pub const CCCR_BRSE: u32 = 1 << 9;
/// CCCR.PXHD: protocol exception handling disabled.
pub const CCCR_PXHD: u32 = 1 << 12;
/// CCCR.EFBI: edge filtering during bus integration.
pub const CCCR_EFBI: u32 = 1 << 13;
/// CCCR.TXP: transmit pause.
pub const CCCR_TXP: u32 = 1 << 14;
/// CCCR.NISO: the Bosch CAN FD frame format in place of ISO 11898-1.
pub const CCCR_NISO: u32 = 1 << 15;
/// The bits of CCCR that the configuration states. INIT, CCE and CSA follow the state of the node.
pub const CCCR_MODE: u32 = CCCR_ASM
    | CCCR_CSR
    | CCCR_MON
    | CCCR_DAR
    | CCCR_TEST
    | CCCR_FDOE
    | CCCR_BRSE
    | CCCR_PXHD
    | CCCR_EFBI
    | CCCR_TXP
    | CCCR_NISO;
/// TEST.LBCK: loopback mode.
pub const TEST_LBCK: u32 = 1 << 4;
/// TEST.LBCK and TEST.TX: the bits of FDCAN_TEST that the driver controls. TEST.RX follows the pin.
pub const TEST_CONTROL: u32 = 0b111 << 4;
/// PSR.BO: the node is in the bus-off state.
pub const PSR_BO: u32 = 1 << 7;
/// IR.RF0L: Rx FIFO 0 lost a frame.
pub const IR_RF0L: u32 = 1 << 3;
/// IR.MRAF: message RAM access failure.
pub const IR_MRAF: u32 = 1 << 17;
/// IR.ELO: overflow of the error logging counter.
pub const IR_ELO: u32 = 1 << 22;
/// IR.EP: the error passive state changed.
pub const IR_EP: u32 = 1 << 23;
/// IR.EW: the error warning state changed.
pub const IR_EW: u32 = 1 << 24;
/// IR.BO: the bus-off state changed.
pub const IR_BO: u32 = 1 << 25;
/// IR.WDI: the message RAM watchdog expired.
pub const IR_WDI: u32 = 1 << 26;
/// IR.PEA: protocol error in the arbitration phase.
pub const IR_PEA: u32 = 1 << 27;
/// IR.PED: protocol error in the data phase.
pub const IR_PED: u32 = 1 << 28;
/// IR.ARA: access to a reserved address.
pub const IR_ARA: u32 = 1 << 29;
/// The flags of FDCAN_IR that [`Fdcan::health`] reports and clears (SPH-DRV-STM32H7-049).
pub const IR_ERRORS: u32 =
    IR_RF0L | IR_MRAF | IR_ELO | IR_EP | IR_EW | IR_BO | IR_WDI | IR_PEA | IR_PED | IR_ARA;
/// GFC: reject each frame that matches no filter (ANFS = ANFE = 10), and each remote frame
/// (RRFS = RRFE = 1) (SPH-DRV-STM32H7-042).
pub const GFC_REJECT: u32 = (0b10 << 4) | (0b10 << 2) | 0b11;
/// XIDAM with the mask not active.
pub const XIDAM_OFF: u32 = 0x1FFF_FFFF;
/// RWD.WDC: the start value of the message RAM watchdog (SPH-DRV-STM32H7-055).
pub const RWD_WDC: u32 = 0xFF;
/// The reset value of FDCAN_DBTP, which the driver keeps when the data phase has no own bit rate.
pub const DBTP_RESET: u32 = 0x0000_0A33;

/// The highest standard identifier.
pub const MAX_STANDARD_ID: u32 = 0x7FF;
/// The highest extended identifier.
pub const MAX_EXTENDED_ID: u32 = 0x1FFF_FFFF;
/// The most filters of one instance, standard and extended together.
pub const MAX_FILTERS: usize = 8;
/// The most data bytes of a frame.
pub const MAX_DATA: usize = 64;
/// The data lengths of CAN FD for each data length code (RM0433, table 489).
pub const FD_LENGTHS: [u8; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 12, 16, 20, 24, 32, 48, 64];
/// The most elements of Rx FIFO 0.
pub const MAX_RX_ELEMENTS: u32 = 64;
/// The most elements of the Tx FIFO.
pub const MAX_TX_ELEMENTS: u32 = 32;
/// The words of an element with 8 data bytes.
pub const CLASSIC_ELEMENT_WORDS: u32 = 4;
/// The words of an element with 64 data bytes.
pub const FD_ELEMENT_WORDS: u32 = 18;
/// The number of reads after which a wait ends with [`Error::Timeout`] (SPH-DRV-STM32H7-051). A frame
/// of 8 bytes at 125 kbit/s takes about 1 ms, which is fewer reads than this bound at the bus clock of
/// the chip layer.
pub const MAX_POLLS: u32 = 100_000;

/// The nominal bit: 8 to 25 time quanta, so that the sample point has a resolution of 4 % or better
/// (SPH-DRV-STM32H7-036).
pub const NOMINAL_QUANTA: (u32, u32) = (8, 25);
/// The data bit: 4 to 25 time quanta. Four quanta is the shortest bit of RM0433, section 56.4.1.
pub const DATA_QUANTA: (u32, u32) = (4, 25);
/// The sample point in thousandths of the bit that the driver accepts.
pub const SAMPLE_POINT: (u32, u32) = (500, 900);

/// Word access to the registers of the FDCAN block, at offsets from its base address.
pub trait Registers {
    /// Reads the word at `offset`.
    fn read(&mut self, offset: u32) -> u32;
    /// Writes the word at `offset`.
    fn write(&mut self, offset: u32, value: u32);
}

/// An error of the driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The bit timing does not fit its register, or the data bit rate is below the nominal bit rate
    /// (SPH-DRV-STM32H7-037).
    Timing,
    /// The message RAM layout does not fit the range of the instance (SPH-DRV-STM32H7-038).
    Layout,
    /// A filter has an identifier or a mask out of the range of its kind, or there are too many.
    Filter,
    /// A status did not arrive within [`MAX_POLLS`] reads (SPH-DRV-STM32H7-051).
    Timeout,
    /// A value read back differs from the configuration (SPH-DRV-STM32H7-040, SPH-DRV-STM32H7-041).
    Configuration,
    /// CCCR.INIT is 1: the node is off the bus, after a bus-off or the safe state
    /// (SPH-DRV-STM32H7-044).
    Offline,
    /// The Tx FIFO is full (SPH-DRV-STM32H7-043).
    Full,
    /// The frame does not fit the format of the instance (SPH-DRV-STM32H7-046).
    Format,
    /// The controller gave an index outside its FIFO, or a remote frame that the filters reject
    /// (SPH-DRV-STM32H7-045).
    Controller,
    /// Recovery was asked while the node is not in the bus-off state (SPH-DRV-STM32H7-050).
    NotBusOff,
    /// The frame of the self-test did not arrive in Rx FIFO 0 (SPH-DRV-STM32H7-054).
    LoopbackMissing,
    /// The frame of the self-test arrived different (SPH-DRV-STM32H7-054).
    LoopbackDiffers,
}

/// One of the two controllers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Instance {
    /// FDCAN1.
    Fdcan1,
    /// FDCAN2.
    Fdcan2,
}

impl Instance {
    /// Gives the offset of the registers of the instance from the base of the block.
    pub fn base(self) -> u32 {
        if let Instance::Fdcan2 = self {
            return FDCAN2;
        }
        FDCAN1
    }
}

/// A bit timing in time quanta. Each value is the length, not the register value minus one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BitTiming {
    /// The kernel clock periods of one time quantum.
    pub prescaler: u32,
    /// The time quanta before the sample point, after the synchronisation segment.
    pub segment1: u32,
    /// The time quanta after the sample point.
    pub segment2: u32,
    /// The resynchronisation jump width in time quanta.
    pub jump_width: u32,
}

impl BitTiming {
    /// Computes the nominal bit timing for `bit_rate` from the kernel clock `kernel_hz`, with the
    /// sample point nearest to `sample_permille` thousandths of the bit. Phase segment 2 has at least
    /// 2 time quanta, so that the jump width is smaller than it: a bit of 8 time quanta has its sample
    /// point at 750. The smallest prescaler wins, which gives the most time quanta. Gives `None` when
    /// no prescaler gives the bit rate exactly with 8 to 25 time quanta (SPH-DRV-STM32H7-036).
    pub fn nominal(kernel_hz: u32, bit_rate: u32, sample_permille: u32) -> Option<BitTiming> {
        compute(kernel_hz, bit_rate, sample_permille, NOMINAL_QUANTA)
    }

    /// Computes the data bit timing of CAN FD, as [`BitTiming::nominal`] with 4 to 25 time quanta.
    pub fn data(kernel_hz: u32, bit_rate: u32, sample_permille: u32) -> Option<BitTiming> {
        compute(kernel_hz, bit_rate, sample_permille, DATA_QUANTA)
    }

    /// Gives the kernel clock periods of one bit.
    pub fn bit_clocks(self) -> u32 {
        let quanta = self
            .segment1
            .saturating_add(self.segment2)
            .saturating_add(1);
        quanta.saturating_mul(self.prescaler)
    }

    /// Gives the value of FDCAN_NBTP, or `None` when a field cannot hold its value, or the jump
    /// width is not smaller than phase segment 2 (SPH-DRV-STM32H7-037).
    pub fn nbtp(self) -> Option<u32> {
        if self.jump_width >= self.segment2 {
            return None;
        }
        let Some(fields) = fields(self, (512, 256, 128, 128)) else {
            return None;
        };
        let (prescaler, segment1, segment2, jump) = fields;
        Some((jump << 25) | (prescaler << 16) | (segment1 << 8) | segment2)
    }

    /// Gives the value of FDCAN_DBTP with the transmitter delay compensation off, or `None` when a
    /// field cannot hold its value (SPH-DRV-STM32H7-037).
    pub fn dbtp(self) -> Option<u32> {
        let Some(fields) = fields(self, (32, 32, 16, 16)) else {
            return None;
        };
        let (prescaler, segment1, segment2, jump) = fields;
        Some((prescaler << 16) | (segment1 << 8) | (segment2 << 4) | jump)
    }
}

/// Gives the register values, each length minus one, when each length is from 1 to its limit in
/// `limits`: prescaler, segment 1, segment 2 and jump width.
fn fields(timing: BitTiming, limits: (u32, u32, u32, u32)) -> Option<(u32, u32, u32, u32)> {
    let (Some(prescaler), Some(segment1), Some(segment2), Some(jump)) = (
        minus_one(timing.prescaler, limits.0),
        minus_one(timing.segment1, limits.1),
        minus_one(timing.segment2, limits.2),
        minus_one(timing.jump_width, limits.3),
    ) else {
        return None;
    };
    Some((prescaler, segment1, segment2, jump))
}

/// Gives `value - 1` when `value` is from 1 to `limit`.
fn minus_one(value: u32, limit: u32) -> Option<u32> {
    if value > limit {
        return None;
    }
    value.checked_sub(1)
}

/// Gives the smallest prescaler from 1 to 512 that divides the kernel clock into the bit rate exactly
/// with a number of time quanta in `quanta`, and the segments of the sample point.
fn compute(
    kernel_hz: u32,
    bit_rate: u32,
    sample_permille: u32,
    quanta: (u32, u32),
) -> Option<BitTiming> {
    if sample_permille < SAMPLE_POINT.0 || sample_permille > SAMPLE_POINT.1 {
        return None;
    }
    let Some(clocks) = exact_division(kernel_hz, bit_rate) else {
        return None;
    };
    timing_of_clocks(clocks, sample_permille, quanta)
}

/// Gives the timing of the smallest prescaler from 1 to 512 that divides a bit of `clocks` kernel
/// clocks into a number of time quanta in `quanta`.
///
/// The number of time quanta falls as the prescaler grows, so the smallest prescaler gives the
/// largest number of time quanta that divides the kernel clocks of one bit. The search goes down
/// through the numbers of time quanta, not up through the 512 prescalers: the first exact divisor
/// gives the prescaler, and a larger prescaler only follows from a smaller divisor.
fn timing_of_clocks(clocks: u32, sample_permille: u32, quanta: (u32, u32)) -> Option<BitTiming> {
    for count in (quanta.0..=quanta.1).rev() {
        let Some(prescaler) = exact_division(clocks, count) else {
            continue;
        };
        if prescaler == 0 || prescaler > 512 {
            return None;
        }
        return segments(prescaler, count, sample_permille);
    }
    None
}

/// Gives `dividend / divisor` when the division leaves no remainder.
fn exact_division(dividend: u32, divisor: u32) -> Option<u32> {
    let (Some(0), Some(quotient)) = (dividend.checked_rem(divisor), dividend.checked_div(divisor))
    else {
        return None;
    };
    Some(quotient)
}

/// Splits a bit of `count` time quanta at the sample point. Phase segment 2 is the rest of the bit
/// after the sample point, rounded, and at least 2 time quanta for a nominal bit, 1 for a data bit.
/// The jump width is phase segment 2 less one time quantum, at least 1.
fn segments(prescaler: u32, count: u32, sample_permille: u32) -> Option<BitTiming> {
    let after = 1000_u32.saturating_sub(sample_permille);
    let rounded = count.saturating_mul(after).saturating_add(500);
    let Some(segment2) = rounded.checked_div(1000) else {
        return None;
    };
    let mut least = 1;
    if count >= NOMINAL_QUANTA.0 {
        least = 2;
    }
    let segment2 = segment2.max(least);
    let Some(before) = count.checked_sub(segment2) else {
        return None;
    };
    let Some(segment1) = minus_sync(before) else {
        return None;
    };
    let jump_width = segment2.saturating_sub(1).max(1);
    Some(BitTiming {
        prescaler,
        segment1,
        segment2,
        jump_width,
    })
}

/// Gives the time quanta before the sample point, less the synchronisation segment, when at least
/// one remains.
fn minus_sync(before: u32) -> Option<u32> {
    let Some(segment1) = before.checked_sub(1) else {
        return None;
    };
    if segment1 == 0 {
        return None;
    }
    Some(segment1)
}

/// The frame format of an instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Classic CAN: CCCR.FDOE = 0, frames of 0 to 8 bytes.
    Classic,
    /// CAN FD in the ISO format with no bit rate switching: CCCR.FDOE = 1, CCCR.BRSE = 0.
    Fd,
    /// CAN FD in the ISO format with the data bit timing for bit rate switching: CCCR.FDOE = 1,
    /// CCCR.BRSE = 1.
    FdSwitched(BitTiming),
}

/// An identifier of 11 or 29 bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Id {
    raw: u32,
    extended: bool,
}

impl Id {
    /// Gives a standard identifier, or `None` above 0x7FF.
    pub fn standard(raw: u32) -> Option<Id> {
        if raw > MAX_STANDARD_ID {
            return None;
        }
        Some(Id {
            raw,
            extended: false,
        })
    }

    /// Gives an extended identifier, or `None` above 0x1FFF_FFFF.
    pub fn extended(raw: u32) -> Option<Id> {
        if raw > MAX_EXTENDED_ID {
            return None;
        }
        Some(Id {
            raw,
            extended: true,
        })
    }

    /// Gives the value of the identifier.
    pub fn raw(self) -> u32 {
        self.raw
    }

    /// Tells whether the identifier has 29 bits.
    pub fn is_extended(self) -> bool {
        self.extended
    }

    /// Gives word 0 of an element: XTD and the identifier at its place (RM0433, section 56.4.20).
    fn element_word(self) -> u32 {
        if self.extended {
            return (1 << 30) | self.raw;
        }
        self.raw << 18
    }
}

/// A data frame. Each byte after its length holds zero (SPH-DRV-STM32H7-047).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    id: Id,
    fd: bool,
    switched: bool,
    length: u8,
    data: [u8; MAX_DATA],
}

impl Frame {
    /// Gives a classic frame of 0 to 8 bytes, or `None` for a longer `data`.
    pub fn classic(id: Id, data: &[u8]) -> Option<Frame> {
        if data.len() > 8 {
            return None;
        }
        Frame::with(id, false, false, data)
    }

    /// Gives a CAN FD frame of a length that the data length code holds, with bit rate switching
    /// when `switched` is true, or `None` for another length (SPH-DRV-STM32H7-046).
    pub fn fd(id: Id, switched: bool, data: &[u8]) -> Option<Frame> {
        Frame::with(id, true, switched, data)
    }

    fn with(id: Id, fd: bool, switched: bool, data: &[u8]) -> Option<Frame> {
        let Ok(length) = u8::try_from(data.len()) else {
            return None;
        };
        if code_of(length).is_none() {
            return None;
        }
        let mut frame = Frame {
            id,
            fd,
            switched,
            length,
            data: [0; MAX_DATA],
        };
        for (slot, byte) in frame.data.iter_mut().zip(data) {
            *slot = *byte;
        }
        Some(frame)
    }

    /// Gives the identifier.
    pub fn id(&self) -> Id {
        self.id
    }

    /// Tells whether the frame is a CAN FD frame.
    pub fn is_fd(&self) -> bool {
        self.fd
    }

    /// Tells whether the frame switches its bit rate in the data phase.
    pub fn is_switched(&self) -> bool {
        self.switched
    }

    /// Gives the data bytes.
    pub fn data(&self) -> &[u8] {
        self.data.get(..usize::from(self.length)).unwrap_or(&[])
    }

    /// Gives each of the 64 data bytes; the bytes after the length hold zero.
    pub fn bytes(&self) -> &[u8; MAX_DATA] {
        &self.data
    }
}

/// Gives the data length code of a length, or `None` for a length that CAN FD cannot hold.
pub fn code_of(length: u8) -> Option<u32> {
    let mut code: u32 = 0;
    for candidate in FD_LENGTHS {
        if candidate == length {
            return Some(code);
        }
        code = code.saturating_add(1);
    }
    None
}

/// Gives the length of a data length code: the table of CAN FD for an FD frame, and at most 8 for a
/// classic frame (RM0433, section 56.4.19).
pub fn length_of(code: u32, fd: bool) -> u8 {
    let index = usize::try_from(code & 0xF).unwrap_or(0);
    let length = FD_LENGTHS.get(index).copied().unwrap_or(0);
    if fd {
        return length;
    }
    length.min(8)
}

/// A classic mask filter: a frame of the kind of the filter matches when the bits of its identifier
/// under `mask` equal those of `id`. A mask of zero matches each identifier of the kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Filter {
    /// True for a filter of 29-bit identifiers.
    pub extended: bool,
    /// The identifier.
    pub id: u32,
    /// The mask.
    pub mask: u32,
}

impl Filter {
    /// Gives the words of the filter element, and whether it has two: the standard element of RM0433,
    /// section 56.4.22, or the extended element of section 56.4.23, each with a classic mask that
    /// stores into Rx FIFO 0. Gives `None` for an identifier or a mask out of the range of the kind.
    pub fn element(self) -> Option<[u32; 2]> {
        let mut limit = MAX_STANDARD_ID;
        if self.extended {
            limit = MAX_EXTENDED_ID;
        }
        if self.id > limit || self.mask > limit {
            return None;
        }
        if self.extended {
            return Some([(0b001 << 29) | self.id, (0b10 << 30) | self.mask]);
        }
        Some([
            (0b10 << 30) | (0b001 << 27) | (self.id << 16) | self.mask,
            0,
        ])
    }
}

/// A range of words of the message RAM.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RamRange {
    /// The first word, counted from the base of the message RAM.
    pub start: u32,
    /// The number of words.
    pub words: u32,
}

/// The configuration of one instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// The controller.
    pub instance: Instance,
    /// The frame format, with the data bit timing of a switched data phase.
    pub mode: Mode,
    /// The nominal bit timing.
    pub nominal: BitTiming,
    /// The filters; the first `filter_count` are used.
    pub filters: [Filter; MAX_FILTERS],
    /// The number of filters that are used.
    pub filter_count: usize,
    /// The range of the message RAM that the instance uses (SPH-DRV-STM32H7-038).
    pub ram: RamRange,
    /// The elements of Rx FIFO 0, 1 to 64.
    pub rx_elements: u32,
    /// The elements of the Tx FIFO, 1 to 32.
    pub tx_elements: u32,
}

/// The number of protected registers that the driver writes and reads back.
const PROTECTED: usize = 18;
/// The most words of the filter elements: two for each filter.
const FILTER_WORDS: usize = 2 * MAX_FILTERS;

/// The register values and the message RAM places of a configuration, which `start` checks before
/// any register access.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Plan {
    base: u32,
    mode: u32,
    protected: [(u32, u32, u32); PROTECTED],
    filter_words: [(u32, u32); FILTER_WORDS],
    filter_word_count: usize,
    ram: RamRange,
    rx_start: u32,
    rx_elements: u32,
    tx_start: u32,
    tx_elements: u32,
    element_words: u32,
    fd: bool,
    switched: bool,
}

/// The register values of the frame format of an instance.
#[derive(Clone, Copy)]
struct Format {
    dbtp: u32,
    mode: u32,
    element_words: u32,
    size_code: u32,
}

/// Gives the frame format of a configuration, or `None` when the data bit timing does not fit its
/// register or is slower than the nominal bit timing (SPH-DRV-STM32H7-037).
fn format_of(config: &Config) -> Option<Format> {
    let fd = Format {
        dbtp: DBTP_RESET,
        mode: CCCR_FDOE,
        element_words: FD_ELEMENT_WORDS,
        size_code: 0b111,
    };
    if let Mode::Fd = config.mode {
        return Some(fd);
    }
    if let Mode::FdSwitched(data) = config.mode {
        let Some(dbtp) = data.dbtp() else {
            return None;
        };
        if data.bit_clocks() > config.nominal.bit_clocks() {
            return None;
        }
        return Some(Format {
            dbtp,
            mode: CCCR_FDOE | CCCR_BRSE,
            ..fd
        });
    }
    Some(Format {
        dbtp: DBTP_RESET,
        mode: 0,
        element_words: CLASSIC_ELEMENT_WORDS,
        size_code: 0,
    })
}

/// Gives the plan of a configuration, or the error that refuses it (SPH-DRV-STM32H7-037,
/// SPH-DRV-STM32H7-038).
fn plan(config: &Config) -> Result<Plan, Error> {
    let Some(nbtp) = config.nominal.nbtp() else {
        return Err(Error::Timing);
    };
    let Some(format) = format_of(config) else {
        return Err(Error::Timing);
    };
    let mode = format.mode;
    let element_words = format.element_words;
    let Some(filters) = config.filters.get(..config.filter_count) else {
        return Err(Error::Filter);
    };
    let mut standard: u32 = 0;
    let mut extended: u32 = 0;
    for filter in filters {
        if filter.element().is_none() {
            return Err(Error::Filter);
        }
        if filter.extended {
            extended = extended.saturating_add(1);
        } else {
            standard = standard.saturating_add(1);
        }
    }
    let Some(places) = places(config, standard, extended, element_words) else {
        return Err(Error::Layout);
    };
    let (flssa, flesa, rx_start, tx_start) = places;
    let (filter_words, filter_word_count) = filter_words(filters, flssa, flesa);
    let sections = Sections {
        standard: (standard, flssa),
        extended: (extended, flesa),
        rx: (config.rx_elements, rx_start),
        tx: (config.tx_elements, tx_start),
    };
    let protected = protected_values(nbtp, &format, &sections);
    Ok(Plan {
        base: config.instance.base(),
        mode,
        protected,
        filter_words,
        filter_word_count,
        ram: config.ram,
        rx_start,
        rx_elements: config.rx_elements,
        tx_start,
        tx_elements: config.tx_elements,
        element_words,
        fd: mode != 0,
        switched: mode & CCCR_BRSE != 0,
    })
}

/// The sections of the message RAM of an instance: for each, the number of elements and the first
/// word.
struct Sections {
    standard: (u32, u32),
    extended: (u32, u32),
    rx: (u32, u32),
    tx: (u32, u32),
}

/// Gives each protected register with its value and the mask of its read-back.
fn protected_values(
    nbtp: u32,
    format: &Format,
    sections: &Sections,
) -> [(u32, u32, u32); PROTECTED] {
    let Sections {
        standard,
        extended,
        rx,
        tx,
    } = sections;
    [
        (NBTP, nbtp, u32::MAX),
        (DBTP, format.dbtp, u32::MAX),
        (TDCR, 0, u32::MAX),
        (RWD, RWD_WDC, 0xFF),
        (GFC, GFC_REJECT, u32::MAX),
        (SIDFC, (standard.0 << 16) | (standard.1 << 2), u32::MAX),
        (XIDFC, (extended.0 << 16) | (extended.1 << 2), u32::MAX),
        (XIDAM, XIDAM_OFF, u32::MAX),
        (RXF0C, (rx.0 << 16) | (rx.1 << 2), u32::MAX),
        (RXBC, 0, u32::MAX),
        (RXF1C, 0, u32::MAX),
        (
            RXESC,
            format.size_code | (format.size_code << 4) | (format.size_code << 8),
            u32::MAX,
        ),
        (TXBC, (tx.0 << 24) | (tx.1 << 2), u32::MAX),
        (TXESC, format.size_code, u32::MAX),
        (TXEFC, 0, u32::MAX),
        (IE, 0, u32::MAX),
        (ILS, 0, u32::MAX),
        (ILE, 0, u32::MAX),
    ]
}

/// Gives the first word of the standard filters, the extended filters, Rx FIFO 0 and the Tx FIFO, in
/// that order in the range of the configuration, or `None` when they do not fit in it or in the
/// message RAM (SPH-DRV-STM32H7-038).
fn places(
    config: &Config,
    standard: u32,
    extended: u32,
    element_words: u32,
) -> Option<(u32, u32, u32, u32)> {
    let rx_in_range = config.rx_elements >= 1 && config.rx_elements <= MAX_RX_ELEMENTS;
    let tx_in_range = config.tx_elements >= 1 && config.tx_elements <= MAX_TX_ELEMENTS;
    if !(rx_in_range && tx_in_range) {
        return None;
    }
    // Each value is far below u32::MAX, so a saturated sum is out of the message RAM and refused.
    let range_end = config.ram.start.saturating_add(config.ram.words);
    if range_end > MESSAGE_RAM_WORDS {
        return None;
    }
    let flssa = config.ram.start;
    let flesa = flssa.saturating_add(standard);
    let rx_start = flesa.saturating_add(extended.saturating_mul(2));
    let tx_start = rx_start.saturating_add(config.rx_elements.saturating_mul(element_words));
    let end = tx_start.saturating_add(config.tx_elements.saturating_mul(element_words));
    if end > range_end {
        return None;
    }
    Some((flssa, flesa, rx_start, tx_start))
}

/// Gives the message RAM word and the value of each word of the filter elements, and the number of
/// words: the standard filters from `flssa` and the extended filters from `flesa`, each in the order
/// of the list.
fn filter_words(filters: &[Filter], flssa: u32, flesa: u32) -> ([(u32, u32); FILTER_WORDS], usize) {
    let mut words = [(0, 0); FILTER_WORDS];
    let mut count: usize = 0;
    let mut slots = words.iter_mut();
    let mut standard = flssa;
    let mut extended = flesa;
    for filter in filters {
        let [first, second] = filter.element().unwrap_or([0, 0]);
        if filter.extended {
            if let Some(slot) = slots.next() {
                *slot = (extended, first);
                count = count.saturating_add(1);
            }
            if let Some(slot) = slots.next() {
                *slot = (extended.saturating_add(1), second);
                count = count.saturating_add(1);
            }
            extended = extended.saturating_add(2);
        } else {
            if let Some(slot) = slots.next() {
                *slot = (standard, first);
                count = count.saturating_add(1);
            }
            standard = standard.saturating_add(1);
        }
    }
    (words, count)
}

/// The error state of an instance (SPH-DRV-STM32H7-049).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Health {
    /// ECR.TEC: the transmit error counter.
    pub transmit_errors: u8,
    /// ECR.REC: the receive error counter.
    pub receive_errors: u8,
    /// ECR.RP: the receive error counter reached the error passive level.
    pub receive_passive: bool,
    /// ECR.CEL: the protocol errors since the last read, up to 255.
    pub error_log: u8,
    /// PSR.EP: the node is error passive.
    pub error_passive: bool,
    /// PSR.EW: an error counter reached the warning level of 96.
    pub warning: bool,
    /// PSR.BO: the node is in the bus-off state.
    pub bus_off: bool,
    /// PSR.LEC: the last error code of the nominal phase; 7 when no event came since the last read.
    pub last_error: u8,
    /// PSR.DLEC: the last error code of the data phase.
    pub data_last_error: u8,
    /// CCCR.INIT: the node is off the bus.
    pub offline: bool,
    /// The flags of [`IR_ERRORS`] that were set; the read clears them.
    pub flags: u32,
}

/// An operation of the driver, for [`max_reads`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    /// [`Fdcan::start`].
    Start,
    /// [`Fdcan::transmit`].
    Transmit,
    /// [`Fdcan::receive`].
    Receive,
    /// [`Fdcan::health`].
    Health,
    /// [`Fdcan::recover`].
    Recover,
    /// [`Fdcan::self_test`].
    SelfTest,
    /// [`Fdcan::check_configuration`].
    CheckConfiguration,
}

/// Gives the most register and message RAM reads of an operation (SPH-DRV-STM32H7-052).
pub fn max_reads(operation: Operation) -> u64 {
    read_bound(MAX_POLLS, operation)
}

/// The reads of the check of the configuration: the protected registers, CCCR, TEST and the filter
/// words.
const CHECK_READS: u64 = 20 + 16;
/// The reads of `receive`: RXF0S, two words of the element, and at most 16 data words.
const RECEIVE_READS: u64 = 19;

fn read_bound(polls: u32, operation: Operation) -> u64 {
    let polls = u64::from(polls);
    let (waits, fixed) = operation_reads(operation);
    polls.saturating_mul(waits).saturating_add(fixed)
}

/// Gives the waits and the other reads of an operation. A wait reads at most the poll bound. An
/// error after the first write of `start`, `self_test` or `recover` adds one wait: the node goes
/// off the bus.
fn operation_reads(operation: Operation) -> (u64, u64) {
    if let Operation::Start = operation {
        // Enter (INIT, CCE), leave (INIT), and the wait of an error.
        return (4, CHECK_READS);
    }
    if let Operation::Transmit = operation {
        return (0, 2);
    }
    if let Operation::Receive = operation {
        return (0, RECEIVE_READS);
    }
    if let Operation::Health = operation {
        return (0, 4);
    }
    if let Operation::Recover = operation {
        return (2, 2);
    }
    if let Operation::SelfTest = operation {
        // Enter and leave two times (6 waits), the reads of the loopback mode (2), the put index (1),
        // the transmission (2 reads, 1 wait), the reception (1 wait and its reads), the check of the
        // configuration, and the wait of an error.
        return (9, 5 + RECEIVE_READS + CHECK_READS);
    }
    (0, CHECK_READS)
}

/// One started instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fdcan {
    plan: Plan,
    /// The reads of one wait: [`MAX_POLLS`], and a small value in the proofs.
    polls: u32,
}

impl Fdcan {
    /// Configures the instance and puts it on the bus (SPH-DRV-STM32H7-039, SPH-DRV-STM32H7-040). A
    /// configuration that the registers or the message RAM range cannot hold is refused with no
    /// register access. After an error of a later step the node is off the bus
    /// (SPH-DRV-STM32H7-053).
    pub fn start<R: Registers>(registers: &mut R, config: &Config) -> Result<Fdcan, Error> {
        Fdcan::start_with(registers, config, MAX_POLLS)
    }

    fn start_with<R: Registers>(
        registers: &mut R,
        config: &Config,
        polls: u32,
    ) -> Result<Fdcan, Error> {
        let planned = plan(config);
        let Ok(plan) = planned else {
            return Err(planned.err().unwrap_or(Error::Configuration));
        };
        let fdcan = Fdcan { plan, polls };
        let result = fdcan.configure(registers);
        if let Err(error) = result {
            fdcan.off_bus(registers);
            return Err(error);
        }
        Ok(fdcan)
    }

    /// The steps of `start` after the check of the configuration.
    fn configure<R: Registers>(&self, registers: &mut R) -> Result<(), Error> {
        if let Err(error) = self.enter(registers, self.plan.mode) {
            return Err(error);
        }
        for (offset, value, _) in self.plan.protected {
            self.write(registers, offset, value);
        }
        self.zero_ram(registers);
        for (word, value) in self.filter_words() {
            self.write_ram(registers, *word, *value);
        }
        if let Err(error) = self.check_configuration(registers) {
            return Err(error);
        }
        self.leave(registers, self.plan.mode)
    }

    /// Gives the message RAM word and the value of each word of the filter elements.
    fn filter_words(&self) -> &[(u32, u32)] {
        self.plan
            .filter_words
            .get(..self.plan.filter_word_count)
            .unwrap_or(&[])
    }

    /// Reads back each protected register, CCCR, TEST and each filter word, and compares them with
    /// the configuration of `start`, with no change of the controller state (SPH-DRV-STM32H7-041).
    pub fn check_configuration<R: Registers>(&self, registers: &mut R) -> Result<(), Error> {
        let mut equal = true;
        for (offset, value, mask) in self.plan.protected {
            equal &= self.read(registers, offset) & mask == value & mask;
        }
        equal &= self.read(registers, CCCR) & CCCR_MODE == self.plan.mode;
        equal &= self.read(registers, TEST) & TEST_CONTROL == 0;
        for (word, value) in self.filter_words() {
            equal &= self.read_ram(registers, *word) == *value;
        }
        if !equal {
            return Err(Error::Configuration);
        }
        Ok(())
    }

    /// Transmits a frame through the Tx FIFO (SPH-DRV-STM32H7-043, SPH-DRV-STM32H7-044,
    /// SPH-DRV-STM32H7-046).
    pub fn transmit<R: Registers>(&self, registers: &mut R, frame: &Frame) -> Result<(), Error> {
        if let Err(error) = self.check_format(frame) {
            return Err(error);
        }
        if self.read(registers, CCCR) & CCCR_INIT != 0 {
            return Err(Error::Offline);
        }
        let status = self.read(registers, TXFQS);
        if status & (1 << 21) != 0 {
            return Err(Error::Full);
        }
        let put = (status >> 16) & 0x1F;
        if put >= self.plan.tx_elements {
            return Err(Error::Controller);
        }
        let element = self
            .plan
            .tx_start
            .saturating_add(put.saturating_mul(self.plan.element_words));
        self.write_element(registers, element, frame);
        self.write(registers, TXBAR, 1_u32.checked_shl(put).unwrap_or(0));
        Ok(())
    }

    /// Refuses a frame that the format of the instance does not hold (SPH-DRV-STM32H7-046).
    fn check_format(&self, frame: &Frame) -> Result<(), Error> {
        let fd_on_classic = frame.fd && !self.plan.fd;
        let switch_unset = frame.switched && !self.plan.switched;
        if fd_on_classic || switch_unset {
            return Err(Error::Format);
        }
        Ok(())
    }

    /// Writes a frame into the Tx buffer element at `element` (RM0433, section 56.4.20).
    fn write_element<R: Registers>(&self, registers: &mut R, element: u32, frame: &Frame) {
        let code = code_of(frame.length).unwrap_or(0);
        let mut control = code << 16;
        if frame.fd {
            control |= 1 << 21;
        }
        if frame.switched {
            control |= 1 << 20;
        }
        self.write_ram(registers, element, frame.id.element_word());
        self.write_ram(registers, element.saturating_add(1), control);
        let data_words = self.plan.element_words.saturating_sub(2);
        let mut word = element.saturating_add(2);
        for chunk in frame
            .data
            .chunks_exact(4)
            .take(usize::try_from(data_words).unwrap_or(0))
        {
            let bytes = <[u8; 4]>::try_from(chunk).unwrap_or([0; 4]);
            self.write_ram(registers, word, u32::from_le_bytes(bytes));
            word = word.saturating_add(1);
        }
    }

    /// Gives the next frame of Rx FIFO 0 and acknowledges it, or `None` when the FIFO is empty
    /// (SPH-DRV-STM32H7-045, SPH-DRV-STM32H7-047).
    pub fn receive<R: Registers>(&self, registers: &mut R) -> Result<Option<Frame>, Error> {
        let status = self.read(registers, RXF0S);
        if status & 0x7F == 0 {
            return Ok(None);
        }
        let get = (status >> 8) & 0x3F;
        if get >= self.plan.rx_elements {
            return Err(Error::Controller);
        }
        let element = self
            .plan
            .rx_start
            .saturating_add(get.saturating_mul(self.plan.element_words));
        let frame = self.read_element(registers, element);
        self.write(registers, RXF0A, get);
        let Some(frame) = frame else {
            return Err(Error::Controller);
        };
        Ok(Some(frame))
    }

    /// Reads the Rx FIFO element at `element` (RM0433, section 56.4.19). Gives `None` for a remote
    /// frame, which the filters reject, and for a CAN FD frame on a classic instance, before a read
    /// of its data words (SPH-DRV-STM32H7-056).
    fn read_element<R: Registers>(&self, registers: &mut R, element: u32) -> Option<Frame> {
        let first = self.read_ram(registers, element);
        let second = self.read_ram(registers, element.saturating_add(1));
        let fd = second & (1 << 21) != 0;
        if fd && !self.plan.fd {
            return None;
        }
        let extended = first & (1 << 30) != 0;
        let mut id = Id {
            raw: (first >> 18) & MAX_STANDARD_ID,
            extended: false,
        };
        if extended {
            id = Id {
                raw: first & MAX_EXTENDED_ID,
                extended: true,
            };
        }
        let mut frame = Frame {
            id,
            fd,
            switched: second & (1 << 20) != 0,
            length: length_of(second >> 16, fd),
            data: [0; MAX_DATA],
        };
        // Each word of the element gives four bytes, and the last word only the bytes inside the
        // length. The data starts as zero, so each byte after the length stays zero.
        let length = usize::from(frame.length);
        let mut remaining = length;
        let mut word = element.saturating_add(2);
        let (chunks, _) = frame.data.as_chunks_mut::<4>();
        for chunk in chunks.iter_mut().take(length.div_ceil(4)) {
            let value = self.read_ram(registers, word) & low_bytes(remaining);
            *chunk = value.to_le_bytes();
            remaining = remaining.saturating_sub(4);
            word = word.saturating_add(1);
        }
        if first & (1 << 29) != 0 {
            return None;
        }
        Some(frame)
    }

    /// Reads the error counters, the protocol status and the error flags, and clears the flags that
    /// it read (SPH-DRV-STM32H7-049, SPH-DRV-STM32H7-055). A read of PSR sets its last error codes to
    /// 7, and a read of ECR clears its logging counter, so no other function of the driver reads them
    /// except [`Fdcan::recover`], which reads PSR.
    ///
    /// The value holds only register facts and no protocol counter, and the driver applies no
    /// threshold to it (SPH-PORT-089, SPH-PORT-090).
    ///
    /// @relation(SPH-PORT-089, SPH-PORT-090, scope=function)
    pub fn health<R: Registers>(&self, registers: &mut R) -> Health {
        let counters = self.read(registers, ECR);
        let status = self.read(registers, PSR);
        let flags = self.read(registers, IR) & IR_ERRORS;
        let offline = self.read_cccr_init(registers);
        if flags != 0 {
            self.write(registers, IR, flags);
        }
        Health {
            transmit_errors: byte_of(counters),
            receive_errors: byte_of(counters >> 8) & 0x7F,
            receive_passive: counters & (1 << 15) != 0,
            error_log: byte_of(counters >> 16),
            error_passive: status & (1 << 5) != 0,
            warning: status & (1 << 6) != 0,
            bus_off: status & PSR_BO != 0,
            last_error: byte_of(status) & 0b111,
            data_last_error: byte_of(status >> 8) & 0b111,
            offline,
            flags,
        }
    }

    fn read_cccr_init<R: Registers>(&self, registers: &mut R) -> bool {
        self.read(registers, CCCR) & CCCR_INIT != 0
    }

    /// Starts the bus-off recovery: clears CCCR.INIT with the configuration kept, only when PSR.BO
    /// reads 1 (SPH-DRV-STM32H7-050). The controller then waits for 129 sequences of 11 recessive
    /// bits before it takes part in the bus again.
    pub fn recover<R: Registers>(&self, registers: &mut R) -> Result<(), Error> {
        if self.read(registers, PSR) & PSR_BO == 0 {
            return Err(Error::NotBusOff);
        }
        if !self.read_cccr_init(registers) {
            return Ok(());
        }
        let result = self.leave(registers, self.plan.mode);
        if let Err(error) = result {
            self.off_bus(registers);
            return Err(error);
        }
        Ok(())
    }

    /// Sends `frame` through the internal loopback and compares the frame in Rx FIFO 0 with it, then
    /// puts back the configuration of `start` (SPH-DRV-STM32H7-054). The node is off the bus for the
    /// test, and each pending frame of both FIFOs is lost: a start-up or on-demand test. The test
    /// uses the internal loopback with the bus monitoring mode, so it drives neither the bus nor
    /// FDCAN_TX (SPH-PORT-088). The driver gives no test that changes the bus or the outputs.
    ///
    /// @relation(SPH-PORT-088, scope=function)
    pub fn self_test<R: Registers>(&self, registers: &mut R, frame: &Frame) -> Result<(), Error> {
        if let Err(error) = self.check_format(frame) {
            return Err(error);
        }
        let result = self.loopback(registers, frame);
        let ending = self.restore(registers);
        if let Err(error) = ending {
            self.off_bus(registers);
            return Err(error);
        }
        result
    }

    /// The loopback part of the self-test: the result of the frame, or an error of the controller.
    fn loopback<R: Registers>(&self, registers: &mut R, frame: &Frame) -> Result<(), Error> {
        let test_mode = self.plan.mode | CCCR_TEST | CCCR_MON;
        if let Err(error) = self.enter(registers, test_mode) {
            return Err(error);
        }
        self.write(registers, TEST, TEST_LBCK);
        // A node with LBCK and no MON drives FDCAN_TX, and a node with no TEST sends on the bus, so
        // the frame goes out only when both read back (SPH-DRV-STM32H7-054).
        let monitored = self.read(registers, CCCR) & (CCCR_TEST | CCCR_MON) == CCCR_TEST | CCCR_MON;
        let looped = self.read(registers, TEST) & TEST_CONTROL == TEST_LBCK;
        if !(monitored && looped) {
            return Err(Error::Configuration);
        }
        if let Err(error) = self.leave(registers, test_mode) {
            return Err(error);
        }
        let put = (self.read(registers, TXFQS) >> 16) & 0x1F;
        if let Err(error) = self.transmit(registers, frame) {
            return Err(error);
        }
        let sent = 1_u32.checked_shl(put).unwrap_or(0);
        if !self.wait(registers, TXBTO, sent, sent) {
            return Err(Error::Timeout);
        }
        if !self.wait_received(registers) {
            return Err(Error::LoopbackMissing);
        }
        let received = self.receive(registers);
        let Ok(Some(received)) = received else {
            return Err(Error::LoopbackDiffers);
        };
        if received != *frame {
            return Err(Error::LoopbackDiffers);
        }
        Ok(())
    }

    /// Puts back the configuration of `start` after the self-test, read back as equal, and puts the
    /// node on the bus.
    fn restore<R: Registers>(&self, registers: &mut R) -> Result<(), Error> {
        if let Err(error) = self.enter(registers, self.plan.mode) {
            return Err(error);
        }
        if let Err(error) = self.check_configuration(registers) {
            return Err(error);
        }
        self.leave(registers, self.plan.mode)
    }

    /// Waits until Rx FIFO 0 holds a frame.
    fn wait_received<R: Registers>(&self, registers: &mut R) -> bool {
        for _ in 0..self.polls {
            if self.read(registers, RXF0S) & 0x7F != 0 {
                return true;
            }
        }
        false
    }

    /// Writes CCCR.INIT and waits for it, then writes CCCR.CCE and waits for it, then writes the bits
    /// `mode` (SPH-DRV-STM32H7-039).
    fn enter<R: Registers>(&self, registers: &mut R, mode: u32) -> Result<(), Error> {
        self.write(registers, CCCR, CCCR_INIT);
        if !self.wait(registers, CCCR, CCCR_INIT, CCCR_INIT) {
            return Err(Error::Timeout);
        }
        self.write(registers, CCCR, CCCR_INIT | CCCR_CCE);
        if !self.wait(registers, CCCR, CCCR_CCE, CCCR_CCE) {
            return Err(Error::Timeout);
        }
        // TEST, MON, FDOE and BRSE take a write only while INIT and CCE read 1 (RM0433, section
        // 56.4.1).
        self.write(registers, CCCR, CCCR_INIT | CCCR_CCE | mode);
        Ok(())
    }

    /// Clears CCCR.INIT with the bits `mode`, and waits until INIT reads 0.
    fn leave<R: Registers>(&self, registers: &mut R, mode: u32) -> Result<(), Error> {
        self.write(registers, CCCR, mode);
        if !self.wait(registers, CCCR, CCCR_INIT, 0) {
            return Err(Error::Timeout);
        }
        Ok(())
    }

    /// Takes the node off the bus: CCCR.INIT with CCE, TEST and MON at 0, and a wait for INIT
    /// (SPH-DRV-STM32H7-053).
    fn off_bus<R: Registers>(&self, registers: &mut R) {
        self.write(registers, CCCR, CCCR_INIT);
        let _ = self.wait(registers, CCCR, CCCR_INIT, CCCR_INIT);
    }

    /// Waits until the bits `mask` of the register at `offset` hold `value`, for at most `polls`
    /// reads (SPH-DRV-STM32H7-051).
    fn wait<R: Registers>(&self, registers: &mut R, offset: u32, mask: u32, value: u32) -> bool {
        for _ in 0..self.polls {
            if self.read(registers, offset) & mask == value {
                return true;
            }
        }
        false
    }

    /// Writes zero to each word of the message RAM range of the instance.
    fn zero_ram<R: Registers>(&self, registers: &mut R) {
        let end = self.plan.ram.start.saturating_add(self.plan.ram.words);
        for word in self.plan.ram.start..end {
            self.write_ram(registers, word, 0);
        }
    }

    fn read<R: Registers>(&self, registers: &mut R, offset: u32) -> u32 {
        registers.read(self.plan.base.saturating_add(offset))
    }

    fn write<R: Registers>(&self, registers: &mut R, offset: u32, value: u32) {
        registers.write(self.plan.base.saturating_add(offset), value);
    }

    fn read_ram<R: Registers>(&self, registers: &mut R, word: u32) -> u32 {
        registers.read(ram_offset(word))
    }

    fn write_ram<R: Registers>(&self, registers: &mut R, word: u32, value: u32) {
        registers.write(ram_offset(word), value);
    }
}

/// Gives the offset from the base of the block of a word of the message RAM.
pub fn ram_offset(word: u32) -> u32 {
    MESSAGE_RAM.saturating_add(word.saturating_mul(4))
}

/// Gives the low byte of a word.
fn byte_of(word: u32) -> u8 {
    u8::try_from(word & 0xFF).unwrap_or(0)
}

/// Gives the mask of the low `count` bytes of a little-endian word: all four bytes for a count of
/// four or more.
fn low_bytes(count: usize) -> u32 {
    if count >= 4 {
        return u32::MAX;
    }
    let bits = u32::try_from(count).unwrap_or(0).saturating_mul(8);
    1_u32.checked_shl(bits).unwrap_or(0).wrapping_sub(1)
}

/// The handle of the peripheral region that the start code gives the task that owns the FDCAN block
/// (SPH-PORT-042).
#[cfg(feature = "task")]
impl Registers for hs_sophron_task_rt::Region {
    fn read(&mut self, offset: u32) -> u32 {
        hs_sophron_task_rt::Region::read(self, offset)
    }

    fn write(&mut self, offset: u32, value: u32) {
        hs_sophron_task_rt::Region::write(self, offset, value);
    }
}

#[cfg(kani)]
mod proofs;
