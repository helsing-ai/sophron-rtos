// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! A model of USART1, DMA1 and the buffer in RAM, after RM0394 sections 39.5.3, 39.8, 11.4 and
//! 11.6. The test drives the line: each call of [`Hardware::receive`] is one character at the end
//! of its stop bit.
//!
//! The model follows these rules of the manual:
//!
//! - USART_CR2, USART_CR3, USART_BRR and the frame bits of USART_CR1 take a write only while UE = 0
//!   (sections 39.8.1 to 39.8.4). A write of UE = 0 resets the flags of USART_ISR (section 39.8.1).
//! - A correct character goes to USART_RDR and sets RXNE. A character that arrives while RXNE = 1
//!   sets ORE and is lost (section 39.5.3).
//! - With DMAR = 1 and DDRE = 0, a character with a framing or noise error sets its flag and keeps
//!   RXNE at 0, so the DMA does not move it (section 39.8.3). [`Hardware::errored_byte_moves`]
//!   gives the other reading of the manual, in which the byte moves.
//! - The DMA serves RXNE on channel 5 when its selection in DMA_CSELR is 0010 (section 11.3.2,
//!   table 45), and writes the byte at DMA_CMAR5 + (N - DMA_CNDTR5). Circular mode reloads
//!   DMA_CNDTR5 after the last byte (section 11.4.5).
//! - DMA_CNDTRx takes a write only while EN = 0 (section 11.6.4). EN does not set while TEIFx = 1
//!   (section 11.4.7).

#![allow(dead_code, reason = "each test file uses part of the model")]

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use hs_sophron_stm32l4_usart::regs::{
    BRR, CCR_CIRC, CCR_DIR, CCR_EN, CCR_MEM2MEM, CCR_MINC, CCR_MSIZE, CCR_PSIZE, CR1, CR1_M0,
    CR1_M1, CR1_OVER8, CR1_RE, CR1_TE, CR1_UE, CR2, CR3, CR3_DDRE, CR3_DMAR, CR3_OVRDIS, Channel,
    DMA_CSELR, DMA_IFCR, DMA_ISR, ICR, ISR, ISR_FE, ISR_NF, ISR_ORE, ISR_RXNE, ISR_TXE, RDR, TDR,
};
use hs_sophron_stm32l4_usart::{Buffer, Config, Registers, Usart};

/// The base of USART1 (RM0394, section 2.2.2).
pub const USART_BASE: u32 = 0x4001_3800;
/// The address of the buffer.
pub const BUFFER_ADDRESS: u32 = 0x2000_8000;
/// The channel of DMA1 that serves USART1_RX.
pub const CHANNEL: u8 = 5;
/// The selection of USART1_RX on DMA1 channel 5 (RM0394, table 45).
pub const REQUEST: u8 = 0b0010;
/// The bits of USART_CR1 that take a write only while UE = 0, among those the driver uses.
const CR1_FRAME: u32 = CR1_M0 | CR1_M1 | CR1_OVER8;
/// The DMA_ISR flag TEIF5.
const TEIF5: u32 = 1 << 19;

/// The configuration of the tests: USART1 at 460 800 Bd from 80 MHz, DMA1 channel 5.
pub fn config() -> Config {
    Config {
        kernel_clock_hz: 80_000_000,
        cpu_clock_hz: 80_000_000,
        baud: 460_800,
        usart_base: USART_BASE,
        channel: CHANNEL,
        request: REQUEST,
    }
}

/// An error of one character on the line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineError {
    /// The stop bit was low.
    Framing,
    /// The samples of a bit disagreed.
    Noise,
}

/// The peripheral of a register access.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Port {
    /// USART1.
    Usart,
    /// DMA1.
    Dma,
}

/// The state of USART1, DMA1 and the buffer.
#[derive(Debug, Default)]
pub struct Hardware {
    usart: BTreeMap<u32, u32>,
    dma: BTreeMap<u32, u32>,
    dma_flags: u32,
    /// DMA_CNDTR5 as the channel counts it.
    remaining: u32,
    /// The buffer in RAM.
    pub ram: Vec<u8>,
    rdr: u8,
    flags: u32,
    tx_wait: u32,
    /// The reads of USART_ISR after a write of USART_TDR, the last of which shows TXE again.
    pub tx_delay: u32,
    /// TXE never sets after a write.
    pub tx_stuck: bool,
    /// The bytes that the transmitter sent.
    pub sent: Vec<u8>,
    /// A write of USART_TDR while TXE = 0.
    pub tdr_overwritten: bool,
    /// The DMA does not serve the request, as when the arbiter serves another channel.
    pub dma_held: bool,
    /// A character with a framing or noise error goes to the buffer.
    pub errored_byte_moves: bool,
    /// Each register write, in order.
    pub writes: Vec<(Port, u32, u32)>,
    /// The reads of USART_ISR.
    pub isr_reads: u32,
    /// The value that a read of DMA_CNDTR5 gives in place of the count.
    pub cndtr_read: Option<u32>,
    /// A write of UE = 0 while channel 5 ran, against RM0394, section 39.8.1.
    pub ue_cleared_with_channel_on: bool,
    /// A write of EN = 0 to a running channel 5 while DMAR = 1, against RM0394, section 11.4.5.
    pub channel_stopped_with_requests_on: bool,
}

/// The shared state of a bench.
pub type Bench = Rc<RefCell<Hardware>>;

/// Creates a bench with a buffer of `capacity` bytes, each 0xEE.
pub fn bench(capacity: usize) -> Bench {
    let hardware = Hardware {
        ram: vec![0xEE; capacity],
        tx_delay: 3,
        ..Hardware::default()
    };
    Rc::new(RefCell::new(hardware))
}

/// Starts the driver on `bench` with [`config`] at time 0.
pub fn start(bench: &Bench) -> Usart<UsartPort, DmaPort, Ram> {
    start_with(bench, config())
}

/// Starts the driver on `bench` with `config` at time 0.
pub fn start_with(bench: &Bench, config: Config) -> Usart<UsartPort, DmaPort, Ram> {
    let started = Usart::start(
        UsartPort(bench.clone()),
        DmaPort(bench.clone()),
        Ram(bench.clone()),
        config,
        0,
    );
    started.expect("the configuration fits")
}

fn channel() -> Channel {
    Channel::new(CHANNEL).expect("channel 5 exists")
}

impl Hardware {
    fn cr1(&self) -> u32 {
        self.usart.get(&CR1).copied().unwrap_or(0)
    }

    fn cr3(&self) -> u32 {
        self.usart.get(&CR3).copied().unwrap_or(0)
    }

    /// Gives the value of a USART register as the driver wrote it.
    pub fn usart_register(&self, offset: u32) -> u32 {
        self.usart.get(&offset).copied().unwrap_or(0)
    }

    /// Sets a USART register, as a fault of the register does.
    pub fn corrupt_usart(&mut self, offset: u32, value: u32) {
        self.usart.insert(offset, value);
    }

    /// Sets a DMA register, as a fault of the register does.
    pub fn corrupt_dma(&mut self, offset: u32, value: u32) {
        self.dma.insert(offset, value);
    }

    /// Gives the value of a DMA register.
    pub fn dma_register(&self, offset: u32) -> u32 {
        self.dma.get(&offset).copied().unwrap_or(0)
    }

    /// A transfer error of channel 5: EN clears and TEIF5 sets (RM0394, section 11.4.7).
    pub fn fail_transfer(&mut self) {
        let ccr = channel().ccr;
        let value = self.dma_register(ccr) & !CCR_EN;
        self.dma.insert(ccr, value);
        self.dma_flags |= TEIF5;
    }

    /// Lets the DMA serve the request again, and serves a waiting byte.
    pub fn release_dma(&mut self) {
        self.dma_held = false;
        self.serve();
    }

    /// One character arrives at the end of its stop bit.
    pub fn receive(&mut self, byte: u8, error: Option<LineError>) {
        let cr1 = self.cr1();
        let receiving = cr1 & CR1_UE != 0 && cr1 & CR1_RE != 0;
        if !receiving {
            return;
        }
        if let Some(error) = error {
            self.flags |= flag_of(error);
            if !self.errored_byte_moves {
                return;
            }
        }
        if self.flags & ISR_RXNE != 0 {
            if self.cr3() & CR3_OVRDIS == 0 {
                self.flags |= ISR_ORE;
            }
            return;
        }
        self.rdr = byte;
        self.flags |= ISR_RXNE;
        self.serve();
    }

    /// Each byte of `bytes` arrives with no error.
    pub fn receive_all(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.receive(*byte, None);
        }
    }

    /// Tells whether channel 5 serves the request of USART1_RX as the driver needs it.
    fn channel_ready(&self) -> bool {
        let channel = channel();
        let ccr = self.dma_register(channel.ccr);
        let wanted = CCR_EN | CCR_CIRC | CCR_MINC;
        let forbidden = CCR_DIR | CCR_MEM2MEM | CCR_PSIZE | CCR_MSIZE;
        let mode = ccr & wanted == wanted && ccr & forbidden == 0;
        let selected = channel.selection_of(self.dma_register(DMA_CSELR)) == u32::from(REQUEST);
        let source = self.dma_register(channel.cpar) == USART_BASE + RDR;
        let requesting = self.cr3() & CR3_DMAR != 0 && self.cr3() & CR3_DDRE == 0;
        mode && selected && source && requesting
    }

    /// The DMA moves USART_RDR to the buffer.
    fn serve(&mut self) {
        let pending = self.flags & ISR_RXNE != 0;
        if self.dma_held || !pending || !self.channel_ready() {
            return;
        }
        let channel = channel();
        let programmed = self.dma_register(channel.cndtr);
        let offset = self
            .dma_register(channel.cmar)
            .wrapping_sub(BUFFER_ADDRESS)
            .wrapping_add(programmed - self.remaining);
        let Some(cell) = self.ram.get_mut(offset as usize) else {
            self.fail_transfer();
            return;
        };
        *cell = self.rdr;
        self.flags &= !ISR_RXNE;
        self.remaining -= 1;
        if self.remaining == 0 {
            self.remaining = programmed;
        }
    }

    fn read_usart(&mut self, offset: u32) -> u32 {
        if offset == ISR {
            return self.read_isr();
        }
        if offset == RDR {
            self.flags &= !ISR_RXNE;
            return u32::from(self.rdr);
        }
        self.usart_register(offset)
    }

    fn read_isr(&mut self) -> u32 {
        self.isr_reads += 1;
        if self.tx_wait > 0 && !self.tx_stuck {
            self.tx_wait -= 1;
        }
        let mut status = self.flags;
        if self.tx_wait == 0 && !self.tx_stuck {
            status |= ISR_TXE;
        }
        status
    }

    fn write_usart(&mut self, offset: u32, value: u32) {
        self.writes.push((Port::Usart, offset, value));
        let enabled = self.cr1() & CR1_UE != 0;
        if offset == ICR {
            self.flags &= !(value & (ISR_FE | ISR_NF | ISR_ORE));
            return;
        }
        if offset == TDR {
            self.transmit(value);
            return;
        }
        if offset == CR1 {
            self.write_cr1(value, enabled);
            return;
        }
        if offset == CR3 && enabled {
            // Only DMAR takes a write while UE = 1, among the bits that the driver uses.
            let kept = self.cr3() & !CR3_DMAR;
            self.usart.insert(CR3, kept | (value & CR3_DMAR));
            return;
        }
        let guarded = offset == CR2 || offset == BRR;
        if guarded && enabled {
            return;
        }
        self.usart.insert(offset, value);
    }

    fn write_cr1(&mut self, value: u32, enabled: bool) {
        let mut value = value;
        if enabled {
            value = (value & !CR1_FRAME) | (self.cr1() & CR1_FRAME);
        }
        if value & CR1_UE == 0 {
            let channel_on = self.dma_register(channel().ccr) & CCR_EN != 0;
            if enabled && channel_on {
                self.ue_cleared_with_channel_on = true;
            }
            self.flags = 0;
            self.tx_wait = 0;
        }
        self.usart.insert(CR1, value);
    }

    fn transmit(&mut self, value: u32) {
        if self.cr1() & CR1_TE == 0 {
            return;
        }
        let busy = self.tx_stuck || self.tx_wait > 0;
        if busy {
            self.tdr_overwritten = true;
        }
        self.sent.push(value as u8);
        self.tx_wait = self.tx_delay;
    }

    fn read_dma(&mut self, offset: u32) -> u32 {
        if offset == DMA_ISR {
            return self.dma_flags;
        }
        if offset == channel().cndtr {
            return self.cndtr_read.unwrap_or(self.remaining);
        }
        self.dma_register(offset)
    }

    fn write_dma(&mut self, offset: u32, value: u32) {
        self.writes.push((Port::Dma, offset, value));
        let channel = channel();
        if offset == DMA_IFCR {
            // CGIFx clears each flag of the channel; another clear bit clears its own flag
            // (RM0394, section 11.6.2).
            let mut clear = value & (0xF << channel.shift);
            if value & channel.clear_flags() != 0 {
                clear = 0xF << channel.shift;
            }
            self.dma_flags &= !clear;
            return;
        }
        let enabled = self.dma_register(channel.ccr) & CCR_EN != 0;
        if offset == channel.cndtr && enabled {
            return;
        }
        if offset == channel.ccr {
            self.write_ccr(value, enabled);
            return;
        }
        self.dma.insert(offset, value);
    }

    fn write_ccr(&mut self, value: u32, enabled: bool) {
        let ccr = channel().ccr;
        let mut value = value;
        if self.dma_flags & TEIF5 != 0 {
            value &= !CCR_EN;
        }
        let falling = enabled && value & CCR_EN == 0;
        if falling && self.cr3() & CR3_DMAR != 0 {
            self.channel_stopped_with_requests_on = true;
        }
        let rising = !enabled && value & CCR_EN != 0;
        if rising {
            self.remaining = self.dma_register(channel().cndtr);
        }
        self.dma.insert(ccr, value);
    }
}

fn flag_of(error: LineError) -> u32 {
    if error == LineError::Framing {
        return ISR_FE;
    }
    ISR_NF
}

/// The registers of USART1.
pub struct UsartPort(pub Bench);

impl Registers for UsartPort {
    fn read(&mut self, offset: u32) -> u32 {
        self.0.borrow_mut().read_usart(offset)
    }

    fn write(&mut self, offset: u32, value: u32) {
        self.0.borrow_mut().write_usart(offset, value);
    }
}

/// The registers of DMA1.
pub struct DmaPort(pub Bench);

impl Registers for DmaPort {
    fn read(&mut self, offset: u32) -> u32 {
        self.0.borrow_mut().read_dma(offset)
    }

    fn write(&mut self, offset: u32, value: u32) {
        self.0.borrow_mut().write_dma(offset, value);
    }
}

/// The buffer in RAM.
pub struct Ram(pub Bench);

impl Buffer for Ram {
    fn address(&self) -> u32 {
        BUFFER_ADDRESS
    }

    fn capacity(&self) -> usize {
        self.0.borrow().ram.len()
    }

    fn read(&mut self, index: usize) -> u8 {
        self.0.borrow().ram[index]
    }
}
