// @relation(SPH-DRV-EQOS-001, SPH-DRV-EQOS-002, SPH-DRV-EQOS-003, SPH-DRV-EQOS-004, SPH-DRV-EQOS-005, SPH-DRV-EQOS-006, SPH-DRV-EQOS-007, SPH-DRV-EQOS-008, SPH-DRV-EQOS-009, SPH-DRV-EQOS-010, SPH-DRV-EQOS-011, SPH-DRV-EQOS-012, SPH-DRV-EQOS-013, SPH-DRV-EQOS-014, SPH-DRV-EQOS-015, SPH-DRV-EQOS-016, SPH-DRV-EQOS-017, SPH-PORT-039, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Driver of the Synopsys DWC Ethernet QoS MAC and its DMA (SPH-DRV-EQOS-001), behind the frame
//! device trait of `hs-sophron-net`, with Clause 22 MDIO access (SPH-DRV-EQOS-010).
//!
//! The driver is a QM crate. It holds no fact of one chip family: the chip layer selects the PHY
//! interface and starts the clocks, the caller gives the bus clock, the MAC address and the link of
//! the board in a [`Config`], and the driver reads the gigabit support, the queues and the FIFO
//! sizes of the IP from its feature registers (SPH-DRV-EQOS-011).
//!
//! # Use
//!
//! - Implement [`Registers`] for the registers of the MAC, and [`DmaMemory`] for one DMA buffer of
//!   [`BUFFER_BYTES`] bytes or more. The `task` feature implements both for the handles that the
//!   start code gives a task. The host tests give a model of the MAC and its DMA.
//! - [`Eqos::new`] resets the MAC, reads its [`Features`], places the descriptor rings and the
//!   frame buffers in the DMA buffer (SPH-DRV-EQOS-002), sets the MAC, the MTL and the DMA, and
//!   starts them.
//! - Give the driver to the smoltcp device of `hs-sophron-net`. After each poll of the network
//!   stack, call [`Eqos::commit`], which gives the new descriptors to the DMA through the tail
//!   pointers. On an interrupt, call [`Eqos::service`].
//!
//! The receive part and the transmit part touch only the DMA buffer, so the owner borrows them at
//! the same time (SPH-DRV-EQOS-009). Only [`Eqos::commit`] writes a tail pointer, after a barrier
//! (SPH-DRV-EQOS-003).
//!
//! # Features
//!
//! - `task`: implements [`Registers`] and [`DmaMemory`] for the peripheral handle and the DMA
//!   buffer of the `hs-sophron-task-rt` crate (SPH-PORT-042, SPH-TGT-012, SPH-TGT-013).
//!
//! # Requirements
//!
//! SPH-DRV-EQOS-001 to SPH-DRV-EQOS-017, and SPH-PORT-039.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

pub mod registers;
#[cfg(feature = "task")]
mod task;

use hs_sophron_net::{FrameDevice, MAX_FRAME, Receive, Transmit};
use registers::*;

/// The number of receive descriptors.
pub const RX_DESCRIPTORS: usize = 6;
/// The number of transmit descriptors.
pub const TX_DESCRIPTORS: usize = 4;
/// The bytes of one frame buffer: an Ethernet frame of [`MAX_FRAME`] bytes, rounded up to a multiple
/// of 64, which `DMA_CH0_Rx_Control.RBSZ` takes as a multiple of 8 on a 64-bit bus.
pub const FRAME_BUFFER: usize = 1536;
/// The bytes of one descriptor.
const DESCRIPTOR: usize = 16;
/// The bytes of the receive part of the DMA buffer: its descriptors, then its frame buffers.
pub const RX_BYTES: usize = RX_DESCRIPTORS * (DESCRIPTOR + FRAME_BUFFER);
/// The bytes of the transmit part of the DMA buffer: its descriptors, then its frame buffers.
pub const TX_BYTES: usize = TX_DESCRIPTORS * (DESCRIPTOR + FRAME_BUFFER);
/// The smallest DMA buffer that the driver takes.
pub const BUFFER_BYTES: usize = RX_BYTES + TX_BYTES;
/// The largest number of reads in the wait for the end of the software reset (SPH-DRV-EQOS-006).
pub const RESET_POLLS: u32 = 1_000_000;
/// The largest number of reads in the wait for the end of an MDIO operation (SPH-DRV-EQOS-006).
pub const MDIO_POLLS: u32 = 100_000;
/// The burst length of the DMA in beats.
const BURST: u32 = 8;
/// The interrupts of the channel: normal and abnormal summaries, a received frame, a sent frame, no
/// free receive descriptor, and a fatal bus error.
const INTERRUPTS: u32 = DMA_NIS | DMA_AIS | DMA_RI | DMA_TI | DMA_RBU | DMA_FBE;
/// The flags of `DMA_CH0_Status` that [`Eqos::service`] clears.
const CLEARED: u32 = DMA_RI | DMA_TI | DMA_RBU | DMA_NIS | DMA_AIS;

/// The access to the registers of the MAC, at offsets from its base.
pub trait Registers {
    /// Reads the word register at `offset`.
    fn read(&mut self, offset: u32) -> u32;
    /// Writes the word register at `offset`.
    fn write(&mut self, offset: u32, value: u32);
}

/// The DMA buffer that holds the descriptor rings and the frame buffers. The memory is not cached,
/// so the processor and the DMA see the same bytes once the write buffer of the processor drains.
pub trait DmaMemory: Sized {
    /// The bus address of the first byte, a multiple of 8 (SPH-DRV-EQOS-016).
    fn address(&self) -> u32;
    /// The number of bytes.
    fn len(&self) -> usize;
    /// Tells whether the buffer holds no byte.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Reads the word at `offset` with a volatile read, or gives `None` outside the buffer.
    fn read_word(&mut self, offset: usize) -> Option<u32>;
    /// Writes the word at `offset` with a volatile write. Gives false outside the buffer.
    fn write_word(&mut self, offset: usize, value: u32) -> bool;
    /// Lends the `len` bytes at `offset` to `f`. Gives `f` back, not called, outside the buffer.
    fn with_bytes<V, F: FnOnce(&mut [u8]) -> V>(
        &mut self,
        offset: usize,
        len: usize,
        f: F,
    ) -> Result<V, F>;
    /// Lends the `len` bytes at `offset` to `f` for a read. Gives `f` back, not called, outside the
    /// buffer.
    fn with_frame<V, F: FnOnce(&[u8]) -> V>(
        &mut self,
        offset: usize,
        len: usize,
        f: F,
    ) -> Result<V, F>;
    /// Executes a data synchronisation barrier. It is also a compiler barrier, so no access moves
    /// across it.
    fn barrier(&mut self);
    /// Divides the buffer at `offset`, a multiple of 4, into two buffers over disjoint bytes. Gives
    /// the buffer back for an offset above its length or off a word.
    fn split_at(self, offset: usize) -> Result<(Self, Self), Self>;
}

/// The facts of the chip, the board and the system that the driver needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// The bus clock of the MAC in hertz, from which the driver computes the MDC divider.
    pub bus_hz: u32,
    /// The MAC address of the station.
    pub mac: [u8; 6],
    /// The speed and the duplex of the board, with which the MAC starts (SPH-DRV-EQOS-017).
    pub link: Link,
}

/// The configuration of the IP, from its feature registers (SPH-DRV-EQOS-011).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Features {
    /// The MAC supports 1000 Mbit/s: `MAC_HW_Feature0.GMIISEL`.
    pub gigabit: bool,
    /// The number of transmit queues: `MAC_HW_Feature2.TXQCNT` plus one.
    pub tx_queues: u32,
    /// The number of receive queues: `MAC_HW_Feature2.RXQCNT` plus one.
    pub rx_queues: u32,
    /// The bytes of the transmit FIFO: 128 << `MAC_HW_Feature1.TXFIFOSIZE`.
    pub tx_fifo: u32,
    /// The bytes of the receive FIFO: 128 << `MAC_HW_Feature1.RXFIFOSIZE`.
    pub rx_fifo: u32,
}

impl Features {
    /// Decodes the words of `MAC_HW_Feature0`, `MAC_HW_Feature1` and `MAC_HW_Feature2`.
    pub fn from_words(feature0: u32, feature1: u32, feature2: u32) -> Features {
        let fifo = |shift: u32| {
            let code = (feature1 >> shift) & HW_FEATURE1_FIFOSIZE_MASK;
            128_u32.checked_shl(code).unwrap_or(0)
        };
        let queues = |shift: u32| ((feature2 >> shift) & HW_FEATURE2_QCNT_MASK).saturating_add(1);
        Features {
            gigabit: feature0 & HW_FEATURE0_GMIISEL != 0,
            tx_queues: queues(HW_FEATURE2_TXQCNT_SHIFT),
            rx_queues: queues(HW_FEATURE2_RXQCNT_SHIFT),
            tx_fifo: fifo(HW_FEATURE1_TXFIFOSIZE_SHIFT),
            rx_fifo: fifo(HW_FEATURE1_RXFIFOSIZE_SHIFT),
        }
    }

    /// Reads the feature registers of the MAC.
    fn read<R: Registers>(registers: &mut R) -> Features {
        Features::from_words(
            registers.read(MAC_HW_FEATURE0),
            registers.read(MAC_HW_FEATURE1),
            registers.read(MAC_HW_FEATURE2),
        )
    }
}

/// Gives the value of a queue size field, TQS or RQS, for a queue that holds the whole FIFO of
/// `bytes`: the number of blocks of 256 bytes minus one. Gives `None` for a FIFO that the field
/// cannot hold.
fn queue_size(bytes: u32) -> Option<u32> {
    let blocks = bytes.checked_div(256).unwrap_or(0);
    let Some(field) = blocks.checked_sub(1) else {
        return None;
    };
    if field > QUEUE_SIZE_MASK {
        return None;
    }
    Some(field)
}

/// A failure of the driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The software reset did not end: a clock from the PHY does not run (SPH-DRV-EQOS-006).
    ResetTimeout,
    /// An MDIO operation did not end (SPH-DRV-EQOS-006).
    MdioTimeout,
    /// The bus clock is outside each range of the MDC divider.
    BusClock,
    /// The DMA buffer is smaller than [`BUFFER_BYTES`], or its address is not a multiple of 8
    /// (SPH-DRV-EQOS-016).
    Buffer,
    /// The feature registers give a FIFO that the queue size field cannot hold: the IP has a
    /// configuration that the driver does not support.
    Features,
    /// A PHY address above 31 or a register address above 31.
    MdioAddress,
    /// The DMA reported a fatal bus error. The driver sends and receives no frame after it
    /// (SPH-DRV-EQOS-008).
    FatalBusError,
}

/// The speed and the duplex of the link, which the MAC takes from the PHY.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link {
    /// True for 100 Mbit/s, false for 10 Mbit/s.
    pub fast: bool,
    /// True for full duplex.
    pub full_duplex: bool,
}

/// What [`Eqos::service`] found in the status of the channel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Events {
    /// The DMA received a frame.
    pub received: bool,
    /// The DMA sent a frame.
    pub sent: bool,
    /// The DMA found no free receive descriptor, and waits for the next receive tail pointer.
    pub receive_stopped: bool,
}

/// Gives the value of `MAC_MDIO_Address.CR` for a bus clock, so that MDC stays below 2.5 MHz, or
/// `None` outside each range. The codes of the field are the same in each configuration of the IP.
pub fn mdc_divider(bus_hz: u32) -> Option<u32> {
    // (lowest bus clock, highest bus clock, CR): CR divides by 16, 26, 42, 62, 102 or 124.
    const RANGES: [(u32, u32, u32); 6] = [
        (20_000_000, 35_000_000, 0b0010),
        (35_000_000, 60_000_000, 0b0011),
        (60_000_000, 100_000_000, 0b0000),
        (100_000_000, 150_000_000, 0b0001),
        (150_000_000, 250_000_000, 0b0100),
        (250_000_000, 300_000_000, 0b0101),
    ];
    for (low, high, value) in RANGES {
        if bus_hz >= low && bus_hz <= high {
            return Some(value);
        }
    }
    None
}

/// Gives the offset of word `word` of descriptor `index` in a part of the DMA buffer.
fn descriptor(index: usize, word: usize) -> usize {
    index
        .saturating_mul(DESCRIPTOR)
        .saturating_add(word.saturating_mul(4))
}

/// Gives the offset of frame buffer `index` in a part of the DMA buffer of `count` descriptors.
fn frame_buffer(count: usize, index: usize) -> usize {
    count
        .saturating_mul(DESCRIPTOR)
        .saturating_add(index.saturating_mul(FRAME_BUFFER))
}

/// Gives the bus address of `offset` in `memory`. Each offset of the driver is below
/// [`BUFFER_BYTES`], so it fits.
fn bus_address<M: DmaMemory>(memory: &M, offset: usize) -> u32 {
    let offset = u32::try_from(offset).unwrap_or(u32::MAX);
    memory.address().saturating_add(offset)
}

/// Gives the index after `index` in a ring of `count` descriptors.
fn next(index: usize, count: usize) -> usize {
    let after = index.saturating_add(1);
    if after >= count { 0 } else { after }
}

/// Gives the tail pointer after the descriptor before `index` in a ring of `count` descriptors: the
/// address of the descriptor at `index`, or the address after the ring when `index` is 0, so that
/// the DMA owns each descriptor up to the tail pointer minus one.
fn tail<M: DmaMemory>(memory: &M, index: usize, count: usize) -> u32 {
    let position = if index == 0 { count } else { index };
    bus_address(memory, descriptor(position, 0))
}

/// The receive part: the receive descriptors and their frame buffers.
pub struct Rx<M: DmaMemory> {
    memory: M,
    index: usize,
    returned: bool,
    stopped: bool,
    dropped: u32,
}

impl<M: DmaMemory> Rx<M> {
    /// Gives descriptor `index` to the DMA: the buffer address first, the word with `OWN` last
    /// (SPH-DRV-EQOS-003).
    fn give(&mut self, index: usize) {
        let address = bus_address(&self.memory, frame_buffer(RX_DESCRIPTORS, index));
        let _ = self.memory.write_word(descriptor(index, 0), address);
        let _ = self.memory.write_word(descriptor(index, 1), 0);
        let _ = self.memory.write_word(descriptor(index, 2), 0);
        let _ = self
            .memory
            .write_word(descriptor(index, 3), DES3_OWN | RDES3_IOC | RDES3_BUF1V);
    }

    /// Gives the current descriptor back to the DMA and moves to the next.
    fn release(&mut self) {
        self.give(self.index);
        self.returned = true;
        self.index = next(self.index, RX_DESCRIPTORS);
    }

    /// Gives the length of the frame at the current descriptor, or `None` when the DMA owns it.
    /// It returns each descriptor of a frame with an error, a context descriptor, and a frame that
    /// spans more than one descriptor to the DMA, and counts it (SPH-DRV-EQOS-007).
    fn current_frame(&mut self) -> Option<usize> {
        if self.stopped {
            return None;
        }
        for _ in 0..RX_DESCRIPTORS {
            let Some(status) = self.memory.read_word(descriptor(self.index, 3)) else {
                return None;
            };
            if status & DES3_OWN != 0 {
                return None;
            }
            let whole = status & (DES3_FD | DES3_LD) == DES3_FD | DES3_LD;
            let failed = status & (RDES3_ES | DES3_CTXT) != 0;
            let len = usize::try_from(status & RDES3_PL).unwrap_or(usize::MAX);
            if whole && !failed && len <= FRAME_BUFFER {
                return Some(len);
            }
            self.dropped = self.dropped.wrapping_add(1);
            self.release();
        }
        None
    }

    /// The number of frames that the driver dropped for an error (SPH-DRV-EQOS-007).
    pub fn dropped(&self) -> u32 {
        self.dropped
    }
}

impl<M: DmaMemory> Receive for Rx<M> {
    fn has_frame(&mut self) -> bool {
        self.current_frame().is_some()
    }

    fn receive<R, F: FnOnce(&[u8]) -> R>(&mut self, f: F) -> Result<R, F> {
        let Some(len) = self.current_frame() else {
            return Err(f);
        };
        // The DMA wrote the frame before it cleared `OWN`; no read of the frame moves before the
        // read of the status.
        self.memory.barrier();
        let offset = frame_buffer(RX_DESCRIPTORS, self.index);
        let value = self.memory.with_frame(offset, len, f);
        if value.is_ok() {
            self.release();
        }
        value
    }
}

/// The transmit part: the transmit descriptors and their frame buffers.
pub struct Tx<M: DmaMemory> {
    memory: M,
    index: usize,
    pending: bool,
    stopped: bool,
}

impl<M: DmaMemory> Transmit for Tx<M> {
    fn can_send(&mut self) -> bool {
        if self.stopped {
            return false;
        }
        let Some(status) = self.memory.read_word(descriptor(self.index, 3)) else {
            return false;
        };
        status & DES3_OWN == 0
    }

    fn send<R, F: FnOnce(&mut [u8]) -> R>(&mut self, len: usize, f: F) -> Result<R, F> {
        if len > MAX_FRAME || !self.can_send() {
            return Err(f);
        }
        let index = self.index;
        let offset = frame_buffer(TX_DESCRIPTORS, index);
        let value = match self.memory.with_bytes(offset, len, f) {
            Ok(value) => value,
            Err(f) => return Err(f),
        };
        let length = u32::try_from(len).unwrap_or(0) & TDES_LENGTH;
        let address = bus_address(&self.memory, offset);
        // The frame and each other word first, the word with `OWN` last (SPH-DRV-EQOS-003).
        let _ = self.memory.write_word(descriptor(index, 0), address);
        let _ = self.memory.write_word(descriptor(index, 1), 0);
        let _ = self
            .memory
            .write_word(descriptor(index, 2), TDES2_IOC | length);
        let _ = self
            .memory
            .write_word(descriptor(index, 3), DES3_OWN | DES3_FD | DES3_LD | length);
        self.pending = true;
        self.index = next(index, TX_DESCRIPTORS);
        Ok(value)
    }
}

/// The MAC and its DMA, with the receive part and the transmit part.
pub struct Eqos<R: Registers, M: DmaMemory> {
    registers: R,
    rx: Rx<M>,
    tx: Tx<M>,
    divider: u32,
    features: Features,
}

impl<R: Registers, M: DmaMemory> Eqos<R, M> {
    /// Resets the MAC, reads its features (SPH-DRV-EQOS-011), places the rings and the frame
    /// buffers in `memory` (SPH-DRV-EQOS-002), sets the MAC, the MTL and the DMA, and starts them.
    ///
    /// # Errors
    ///
    /// [`Error::BusClock`] for a bus clock outside each MDC range, [`Error::Buffer`] for a buffer
    /// that is too small or not aligned, [`Error::ResetTimeout`] when the software reset does not
    /// end (SPH-DRV-EQOS-006), and [`Error::Features`] for a FIFO that the driver cannot give to
    /// queue 0.
    pub fn new(mut registers: R, memory: M, config: Config) -> Result<Eqos<R, M>, Error> {
        let Some(divider) = mdc_divider(config.bus_hz) else {
            return Err(Error::BusClock);
        };
        let aligned = memory.address().is_multiple_of(8);
        if memory.len() < BUFFER_BYTES || !aligned {
            return Err(Error::Buffer);
        }
        let Ok((rx_memory, tx_memory)) = memory.split_at(RX_BYTES) else {
            return Err(Error::Buffer);
        };
        reset(&mut registers)?;
        let features = Features::read(&mut registers);
        let mut eqos = Eqos {
            registers,
            rx: Rx {
                memory: rx_memory,
                index: 0,
                returned: false,
                stopped: false,
                dropped: 0,
            },
            tx: Tx {
                memory: tx_memory,
                index: 0,
                pending: false,
                stopped: false,
            },
            divider,
            features,
        };
        eqos.configure(&config)?;
        eqos.start_rings();
        eqos.start();
        Ok(eqos)
    }

    /// Sets the DMA mode, the MAC address, the MAC, the counters and the MTL: fixed priority with
    /// receive first, store-and-forward and no ARP offload (SPH-DRV-EQOS-004, SPH-DRV-EQOS-005),
    /// fixed bursts (SPH-DRV-EQOS-014), the link of the board (SPH-DRV-EQOS-012,
    /// SPH-DRV-EQOS-017), each counter interrupt masked (SPH-DRV-EQOS-015), and queue 0
    /// (SPH-DRV-EQOS-013).
    fn configure(&mut self, config: &Config) -> Result<(), Error> {
        let registers = &mut self.registers;
        registers.write(DMAMR, DMAMR_DA);
        registers.write(DMASBMR, DMASBMR_AAL | DMASBMR_FB);
        let [a, b, c, d, e, f] = config.mac;
        registers.write(MACA0HR, u32::from(e) | (u32::from(f) << 8));
        registers.write(MACA0LR, u32::from_le_bytes([a, b, c, d]));
        let port = if self.features.gigabit { MACCR_PS } else { 0 };
        registers.write(MACCR, link_bits(config.link) | port | MACCR_ACS | MACCR_CST);
        registers.write(MACPFR, 0);
        registers.write(MMC_RX_INTERRUPT_MASK, MMC_MASK_ALL);
        registers.write(MMC_TX_INTERRUPT_MASK, MMC_MASK_ALL);
        self.configure_queues()?;
        let registers = &mut self.registers;
        registers.write(DMACCR, 0);
        registers.write(DMACTXCR, BURST << PBL_SHIFT);
        let size = u32::try_from(FRAME_BUFFER).unwrap_or(0);
        registers.write(
            DMACRXCR,
            (size << DMACRXCR_RBSZ_SHIFT) | (BURST << PBL_SHIFT),
        );
        Ok(())
    }

    /// Sets store-and-forward on queue 0. On a MAC with more than one queue in a direction, it also
    /// enables queue 0 and gives it the whole FIFO of the direction (SPH-DRV-EQOS-013); with one
    /// queue, the fields are read-only.
    fn configure_queues(&mut self) -> Result<(), Error> {
        let features = self.features;
        let mut tx_mode = MTLTXQOMR_TSF;
        if features.tx_queues > 1 {
            let Some(size) = queue_size(features.tx_fifo) else {
                return Err(Error::Features);
            };
            tx_mode |= MTLTXQOMR_TXQEN_ENABLED | (size << MTLTXQOMR_TQS_SHIFT);
        }
        let mut rx_mode = MTLRXQOMR_RSF;
        if features.rx_queues > 1 {
            let Some(size) = queue_size(features.rx_fifo) else {
                return Err(Error::Features);
            };
            rx_mode |= size << MTLRXQOMR_RQS_SHIFT;
        }
        self.registers.write(MTLTXQOMR, tx_mode);
        self.registers.write(MTLRXQOMR, rx_mode);
        if features.rx_queues > 1 {
            self.registers.write(MAC_RXQ_CTRL0, RXQ0EN_GENERIC);
        }
        Ok(())
    }

    /// Writes the receive descriptors with each one owned by the DMA and the transmit descriptors
    /// with none, then the list addresses, the ring lengths and the tail pointers.
    fn start_rings(&mut self) {
        for index in 0..TX_DESCRIPTORS {
            for word in 0..4 {
                let _ = self.tx.memory.write_word(descriptor(index, word), 0);
            }
        }
        for index in 0..RX_DESCRIPTORS {
            self.rx.give(index);
        }
        let rx_base = self.rx.memory.address();
        let tx_base = self.tx.memory.address();
        let registers = &mut self.registers;
        registers.write(DMACTXDLAR, tx_base);
        registers.write(DMACRXDLAR, rx_base);
        registers.write(DMACTXRLR, u32::try_from(TX_DESCRIPTORS - 1).unwrap_or(0));
        registers.write(DMACRXRLR, u32::try_from(RX_DESCRIPTORS - 1).unwrap_or(0));
        self.rx.memory.barrier();
        // The transmit tail starts at the base: the DMA owns no transmit descriptor.
        self.registers.write(DMACTXDTPR, tx_base);
        self.registers
            .write(DMACRXDTPR, tail(&self.rx.memory, 0, RX_DESCRIPTORS));
    }

    /// Enables the interrupts of the channel, the MAC transmitter and receiver, and the two DMA
    /// channels.
    fn start(&mut self) {
        let registers = &mut self.registers;
        registers.write(DMACIER, INTERRUPTS);
        let maccr = registers.read(MACCR);
        registers.write(MACCR, maccr | MACCR_TE | MACCR_RE);
        let txcr = registers.read(DMACTXCR);
        registers.write(DMACTXCR, txcr | DMACTXCR_ST);
        let rxcr = registers.read(DMACRXCR);
        registers.write(DMACRXCR, rxcr | DMACRXCR_SR);
    }

    /// Sets the speed and the duplex of the MAC to those of the link. `PS` keeps its value
    /// (SPH-DRV-EQOS-012).
    pub fn set_link(&mut self, link: Link) {
        let maccr = self.registers.read(MACCR) & !(MACCR_FES | MACCR_DM | MACCR_ARPEN);
        self.registers.write(MACCR, maccr | link_bits(link));
    }

    /// The configuration of the IP that the feature registers gave (SPH-DRV-EQOS-011).
    pub fn features(&self) -> Features {
        self.features
    }

    /// Gives the new descriptors to the DMA: one barrier, then the tail pointer of each ring that
    /// has a new descriptor (SPH-DRV-EQOS-003). A receive tail pointer also restarts a receive DMA
    /// that found no free descriptor.
    pub fn commit(&mut self) {
        let returned = core::mem::take(&mut self.rx.returned);
        let pending = core::mem::take(&mut self.tx.pending);
        if !(returned || pending) {
            return;
        }
        self.tx.memory.barrier();
        if pending {
            let pointer = tail(&self.tx.memory, self.tx.index, TX_DESCRIPTORS);
            self.registers.write(DMACTXDTPR, pointer);
        }
        if returned {
            let pointer = tail(&self.rx.memory, self.rx.index, RX_DESCRIPTORS);
            self.registers.write(DMACRXDTPR, pointer);
        }
    }

    /// Reads the status of the channel and clears its flags.
    ///
    /// # Errors
    ///
    /// [`Error::FatalBusError`] when the DMA reported a fatal bus error. The driver then sends and
    /// receives no frame (SPH-DRV-EQOS-008), and only a reset of the MAC recovers it.
    pub fn service(&mut self) -> Result<Events, Error> {
        let status = self.registers.read(DMACSR);
        if status & DMA_FBE != 0 || self.rx.stopped {
            self.rx.stopped = true;
            self.tx.stopped = true;
            return Err(Error::FatalBusError);
        }
        let cleared = status & CLEARED;
        if cleared != 0 {
            self.registers.write(DMACSR, cleared);
        }
        Ok(Events {
            received: status & DMA_RI != 0,
            sent: status & DMA_TI != 0,
            receive_stopped: status & DMA_RBU != 0,
        })
    }

    /// Reads Clause 22 register `register` of the PHY at address `phy` (SPH-DRV-EQOS-010).
    ///
    /// # Errors
    ///
    /// [`Error::MdioAddress`] for an address above 31, and [`Error::MdioTimeout`] when the
    /// operation does not end (SPH-DRV-EQOS-006).
    pub fn mdio_read(&mut self, phy: u8, register: u8) -> Result<u16, Error> {
        self.mdio(phy, register, MDIOAR_GOC_READ)?;
        let value = self.registers.read(MACMDIODR) & 0xFFFF;
        Ok(u16::try_from(value).unwrap_or(0))
    }

    /// Writes `value` into Clause 22 register `register` of the PHY at address `phy`
    /// (SPH-DRV-EQOS-010).
    ///
    /// # Errors
    ///
    /// As for [`Eqos::mdio_read`].
    pub fn mdio_write(&mut self, phy: u8, register: u8, value: u16) -> Result<(), Error> {
        if phy > 31 || register > 31 {
            return Err(Error::MdioAddress);
        }
        wait_mdio(&mut self.registers)?;
        self.registers.write(MACMDIODR, u32::from(value));
        self.mdio(phy, register, MDIOAR_GOC_WRITE)
    }

    /// Starts one MDIO operation and waits for its end. The wait before the start covers an
    /// operation that an earlier failure left running.
    fn mdio(&mut self, phy: u8, register: u8, operation: u32) -> Result<(), Error> {
        if phy > 31 || register > 31 {
            return Err(Error::MdioAddress);
        }
        wait_mdio(&mut self.registers)?;
        let command = (u32::from(phy) << MDIOAR_PA_SHIFT)
            | (u32::from(register) << MDIOAR_RDA_SHIFT)
            | (self.divider << MDIOAR_CR_SHIFT)
            | operation
            | MDIOAR_MB;
        self.registers.write(MACMDIOAR, command);
        wait_mdio(&mut self.registers)
    }

    /// The receive part, for its counters.
    pub fn rx(&self) -> &Rx<M> {
        &self.rx
    }
}

impl<R: Registers, M: DmaMemory> FrameDevice for Eqos<R, M> {
    type Rx = Rx<M>;
    type Tx = Tx<M>;

    fn parts(&mut self) -> (&mut Rx<M>, &mut Tx<M>) {
        (&mut self.rx, &mut self.tx)
    }
}

/// Gives the bits of `MAC_Configuration` for the speed and the duplex of a link.
fn link_bits(link: Link) -> u32 {
    let mut bits = 0;
    if link.fast {
        bits |= MACCR_FES;
    }
    if link.full_duplex {
        bits |= MACCR_DM;
    }
    bits
}

/// Starts the software reset and waits for its end, for at most [`RESET_POLLS`] reads
/// (SPH-DRV-EQOS-006).
fn reset<R: Registers>(registers: &mut R) -> Result<(), Error> {
    registers.write(DMAMR, DMAMR_SWR);
    for _ in 0..RESET_POLLS {
        if registers.read(DMAMR) & DMAMR_SWR == 0 {
            return Ok(());
        }
    }
    Err(Error::ResetTimeout)
}

/// Waits until no MDIO operation runs, for at most [`MDIO_POLLS`] reads (SPH-DRV-EQOS-006).
fn wait_mdio<R: Registers>(registers: &mut R) -> Result<(), Error> {
    for _ in 0..MDIO_POLLS {
        if registers.read(MACMDIOAR) & MDIOAR_MB == 0 {
            return Ok(());
        }
    }
    Err(Error::MdioTimeout)
}
