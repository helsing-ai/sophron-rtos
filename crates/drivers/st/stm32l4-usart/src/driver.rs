// @relation(SPH-DRV-STM32L4-030, SPH-DRV-STM32L4-031, SPH-DRV-STM32L4-032, SPH-DRV-STM32L4-033, SPH-DRV-STM32L4-034, SPH-DRV-STM32L4-035, SPH-DRV-STM32L4-036, SPH-DRV-STM32L4-037, SPH-DRV-STM32L4-038, SPH-DRV-STM32L4-039, SPH-DRV-STM32L4-040, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The driver: the start, the drain of the received bytes, the write and the read-back.

use crate::baud::baud_rate;
use crate::cursor;
use crate::regs::{
    BRR, CCR_VALUE, CR1, CR1_RE, CR1_TE, CR1_UE, CR1_VALUE, CR2, CR2_VALUE, CR3, CR3_DMAR,
    CR3_VALUE, Channel, DMA_CSELR, DMA_IFCR, ICR, ICR_FECF, ICR_NCF, ICR_ORECF, ISR, ISR_FE,
    ISR_NF, ISR_ORE, ISR_TXE, MAX_REQUEST, RDR, TDR,
};

/// The most bytes of one write (SPH-DRV-STM32L4-038).
pub const MAX_WRITE: usize = 16;
/// The reads of USART_ISR for one byte of a write, for each unit of USARTDIV and each unit of the
/// clock ratio R (SPH-DRV-STM32L4-037). One character takes 10 × USARTDIV periods of the kernel
/// clock, so 10 × USARTDIV × R processor cycles, and one read takes at least one processor cycle,
/// so the bound covers a character with a margin of two.
pub const TX_POLLS_PER_DIVIDER: u32 = 20;
/// The smallest buffer (SPH-DRV-STM32L4-034): the late drain of SPH-DRV-STM32L4-036 needs N - 2
/// characters.
pub const MIN_BUFFER: usize = 2;
/// The largest buffer: DMA_CNDTRx holds 16 bits (RM0394, section 11.6.4).
pub const MAX_BUFFER: usize = 0xFFFF;

/// Word access to the registers of one peripheral, at offsets from its base address.
pub trait Registers {
    /// Reads the register at `offset`.
    fn read(&mut self, offset: u32) -> u32;
    /// Writes the register at `offset`.
    fn write(&mut self, offset: u32, value: u32);
}

/// The circular buffer in RAM that the DMA channel writes.
pub trait Buffer {
    /// The address of the first byte, for DMA_CMARx.
    fn address(&self) -> u32;
    /// The number of bytes, N.
    fn capacity(&self) -> usize;
    /// Reads the byte at `index`, below N, with a read that sees each write of the DMA channel.
    fn read(&mut self, index: usize) -> u8;
}

/// The configuration of one USART and its DMA channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// The kernel clock of the USART in Hz, as RCC_CCIPR selects it.
    pub kernel_clock_hz: u32,
    /// The clock of the processor that runs the driver, in Hz. The bound of each wait for TXE
    /// grows with its ratio to the kernel clock (SPH-DRV-STM32L4-037).
    pub cpu_clock_hz: u32,
    /// The baud rate.
    pub baud: u32,
    /// The base address of the USART, from which the DMA channel reads USART_RDR.
    pub usart_base: u32,
    /// The DMA channel, 1 to 7.
    pub channel: u8,
    /// The request selection of the channel in DMA_CSELR, 0 to 15.
    pub request: u8,
}

/// A configuration that the driver refuses before its first register write (SPH-DRV-STM32L4-034).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigError {
    /// The baud rate is 0, or its error is above 1 %.
    Baud,
    /// USARTDIV is below 16 or above 65 535.
    Divider,
    /// The DMA channel is outside 1 to 7.
    Channel,
    /// The request selection is above 15.
    Request,
    /// The buffer holds fewer than 2 or more than 65 535 bytes.
    Buffer,
    /// The address of USART_RDR does not fit 32 bits.
    Address,
}

/// A write that the driver ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteError {
    /// The write holds more than [`MAX_WRITE`] bytes. The driver wrote no register.
    TooLong,
    /// TXE did not set within [`Usart::polls_per_byte`] reads. The bytes before were written.
    Timeout,
}

/// The events that the driver counted since the start. Each count stops at `u32::MAX`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Drains that found FE set (SPH-DRV-STM32L4-035).
    pub framing: u32,
    /// Drains that found NF set (SPH-DRV-STM32L4-035).
    pub noise: u32,
    /// Drains that found ORE set (SPH-DRV-STM32L4-035).
    pub overrun: u32,
    /// Drains later than the time of N - 2 characters (SPH-DRV-STM32L4-036).
    pub late: u32,
    /// Drains that read DMA_CNDTRx above N (SPH-DRV-STM32L4-040).
    pub position: u32,
}

/// Whether each configuration register equals the value of the start (SPH-DRV-STM32L4-039).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Health {
    /// USART_CR1.
    pub cr1_intact: bool,
    /// USART_CR2.
    pub cr2_intact: bool,
    /// USART_CR3.
    pub cr3_intact: bool,
    /// USART_BRR.
    pub brr_intact: bool,
    /// DMA_CCRx. A transfer error clears its EN bit.
    pub ccr_intact: bool,
    /// DMA_CPARx.
    pub cpar_intact: bool,
    /// DMA_CMARx.
    pub cmar_intact: bool,
    /// The selection field of the channel in DMA_CSELR.
    pub selection_intact: bool,
}

/// The configuration after its check: each value that the start writes.
#[derive(Clone, Copy)]
struct Checked {
    divider: u16,
    /// The processor clock divided by the kernel clock, rounded up, at least 1.
    ratio: u32,
    channel: Channel,
    capacity: usize,
    cndtr: u32,
    cpar: u32,
    cmar: u32,
}

/// One USART that receives through a DMA channel in circular mode.
pub struct Usart<U: Registers, D: Registers, B: Buffer> {
    usart: U,
    dma: D,
    buffer: B,
    baud: u32,
    request: u8,
    checked: Checked,
    /// The index of the next byte that the owner takes.
    read: usize,
    /// The time of the start, or of the last drain after which no received byte stayed.
    since_us: u64,
    counts: Counts,
}

/// Refuses a configuration that the registers cannot hold or that the receiver does not tolerate
/// (SPH-DRV-STM32L4-034).
fn check(config: Config, buffer: &impl Buffer) -> Result<Checked, ConfigError> {
    let rate = baud_rate(config.kernel_clock_hz, config.baud);
    let Ok(rate) = rate else {
        return Err(error_of(rate));
    };
    let Some(channel) = Channel::new(config.channel) else {
        return Err(ConfigError::Channel);
    };
    if config.request > MAX_REQUEST {
        return Err(ConfigError::Request);
    }
    let capacity = buffer.capacity();
    if !(MIN_BUFFER..=MAX_BUFFER).contains(&capacity) {
        return Err(ConfigError::Buffer);
    }
    let Ok(cndtr) = u32::try_from(capacity) else {
        return Err(ConfigError::Buffer);
    };
    let Some(cpar) = config.usart_base.checked_add(RDR) else {
        return Err(ConfigError::Address);
    };
    Ok(Checked {
        divider: rate.divider,
        ratio: clock_ratio(config.cpu_clock_hz, config.kernel_clock_hz),
        channel,
        capacity,
        cndtr,
        cpar,
        cmar: buffer.address(),
    })
}

/// Gives the processor clock divided by the kernel clock, rounded up, and at least 1
/// (SPH-DRV-STM32L4-037). The check of the baud rate refuses a kernel clock of 0 first.
fn clock_ratio(cpu_clock_hz: u32, kernel_clock_hz: u32) -> u32 {
    let Some(rounded_down) = cpu_clock_hz.checked_div(kernel_clock_hz) else {
        return 1;
    };
    let remainder = cpu_clock_hz.checked_rem(kernel_clock_hz).unwrap_or(0);
    let rounded_up = if remainder == 0 {
        rounded_down
    } else {
        rounded_down.saturating_add(1)
    };
    rounded_up.max(1)
}

/// Gives the error of a failed result.
fn error_of<T>(result: Result<T, ConfigError>) -> ConfigError {
    let Err(error) = result else {
        return ConfigError::Baud;
    };
    error
}

impl<U: Registers, D: Registers, B: Buffer> Usart<U, D, B> {
    /// Checks the configuration, stops the USART and the channel, and then programs the DMA channel
    /// and the USART, in the order of RM0394, sections 11.4.5 and 39.5.3. Gives the error, with no
    /// register access, for a configuration that the check refuses (SPH-DRV-STM32L4-034). `now_us`
    /// starts the clock of the late drain (SPH-DRV-STM32L4-036). The kernel clock, the pins and the
    /// reset of the peripherals are the work of the chip layer.
    ///
    /// The start also restarts a channel that a transfer error stopped: it clears the flags of the
    /// channel, which DMA_CCRx.EN needs (RM0394, section 11.4.7).
    pub fn start(
        usart: U,
        dma: D,
        buffer: B,
        config: Config,
        now_us: u64,
    ) -> Result<Usart<U, D, B>, ConfigError> {
        let checked = check(config, &buffer);
        let Ok(checked) = checked else {
            return Err(error_of(checked));
        };
        let mut driver = Usart {
            usart,
            dma,
            buffer,
            baud: config.baud,
            request: config.request,
            checked,
            read: 0,
            since_us: now_us,
            counts: Counts::default(),
        };
        driver.stop();
        driver.program_channel();
        driver.program_usart();
        Ok(driver)
    }

    /// Stops a USART and a channel that may run, in the order of the manual: no new DMA request
    /// before the channel stops (RM0394, section 11.4.5), and the channel off before UE = 0
    /// (section 39.8.1). DMAR takes a write while UE = 1; the other bits of USART_CR3 keep their
    /// value.
    fn stop(&mut self) {
        let cr3 = self.usart.read(CR3);
        self.usart.write(CR3, cr3 & !CR3_DMAR);
        self.dma.write(self.checked.channel.ccr, 0);
        self.usart.write(CR1, 0);
    }

    /// Programs the stopped channel from the peripheral to the buffer in circular mode
    /// (SPH-DRV-STM32L4-033), in the order of RM0394, section 11.4.5. The clear of the flags of the
    /// channel lets EN set after a transfer error (section 11.4.7).
    fn program_channel(&mut self) {
        let channel = self.checked.channel;
        self.dma.write(DMA_IFCR, channel.clear_flags());
        self.dma.write(channel.cpar, self.checked.cpar);
        self.dma.write(channel.cmar, self.checked.cmar);
        self.dma.write(channel.cndtr, self.checked.cndtr);
        let cselr = self.dma.read(DMA_CSELR);
        self.dma
            .write(DMA_CSELR, channel.with_selection(cselr, self.request));
        self.dma.write(channel.ccr, CCR_VALUE);
    }

    /// Programs the USART while UE = 0, then sets UE, and then TE and RE (SPH-DRV-STM32L4-032;
    /// RM0394, sections 39.5.2 and 39.5.3).
    fn program_usart(&mut self) {
        self.usart.write(CR2, CR2_VALUE);
        self.usart.write(CR3, CR3_VALUE);
        self.usart.write(BRR, u32::from(self.checked.divider));
        self.usart.write(CR1, CR1_UE);
        self.usart.write(CR1, CR1_UE | CR1_TE | CR1_RE);
    }

    /// Takes the received bytes into `out`, in the order of reception, and gives their number
    /// (SPH-DRV-STM32L4-031). Bytes that `out` cannot hold stay for the next drain. Before the
    /// bytes, it counts and clears each reception error flag (SPH-DRV-STM32L4-035), and counts a
    /// late drain (SPH-DRV-STM32L4-036). A position of the channel outside the buffer gives no byte
    /// (SPH-DRV-STM32L4-040). `now_us` is the time of the drain in µs, from the clock of the start.
    pub fn drain(&mut self, now_us: u64, out: &mut [u8]) -> usize {
        self.take_errors();
        let capacity = self.checked.capacity;
        let remaining = self.dma.read(self.checked.channel.cndtr);
        let Some(write) = cursor::write_index(capacity, remaining) else {
            self.counts.position = self.counts.position.saturating_add(1);
            return 0;
        };
        let elapsed = now_us.saturating_sub(self.since_us);
        if cursor::is_late(elapsed, self.baud, capacity) {
            self.counts.late = self.counts.late.saturating_add(1);
        }
        let waiting = cursor::pending(self.read, write, capacity);
        let count = waiting.min(out.len());
        for slot in out.iter_mut().take(count) {
            *slot = self.buffer.read(self.read);
            self.read = cursor::next(self.read, capacity);
        }
        if count == waiting {
            self.since_us = now_us;
        }
        count
    }

    /// Reads FE, NF and ORE, counts each that is set, and clears them in one write of USART_ICR
    /// (SPH-DRV-STM32L4-035). The receiver and the channel go on.
    fn take_errors(&mut self) {
        let status = self.usart.read(ISR);
        let mut clear = 0;
        if status & ISR_FE != 0 {
            clear |= ICR_FECF;
            self.counts.framing = self.counts.framing.saturating_add(1);
        }
        if status & ISR_NF != 0 {
            clear |= ICR_NCF;
            self.counts.noise = self.counts.noise.saturating_add(1);
        }
        if status & ISR_ORE != 0 {
            clear |= ICR_ORECF;
            self.counts.overrun = self.counts.overrun.saturating_add(1);
        }
        if clear != 0 {
            self.usart.write(ICR, clear);
        }
    }

    /// Writes `bytes` to USART_TDR, each after TXE sets (SPH-DRV-STM32L4-037). Refuses more than
    /// [`MAX_WRITE`] bytes before any register access (SPH-DRV-STM32L4-038). Each wait for TXE ends
    /// after [`Usart::polls_per_byte`] reads, so one write reads USART_ISR at most `bytes.len() ×
    /// polls_per_byte()` times.
    pub fn write(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        if bytes.len() > MAX_WRITE {
            return Err(WriteError::TooLong);
        }
        let polls = self.polls_per_byte();
        for byte in bytes {
            if !self.wait_for_txe(polls) {
                return Err(WriteError::Timeout);
            }
            self.usart.write(TDR, u32::from(*byte));
        }
        Ok(())
    }

    /// Waits for TXE, at most `polls` reads of USART_ISR.
    fn wait_for_txe(&mut self, polls: u32) -> bool {
        for _ in 0..polls {
            if self.usart.read(ISR) & ISR_TXE != 0 {
                return true;
            }
        }
        false
    }

    /// The reads of USART_ISR after which the wait for TXE of one byte ends:
    /// [`TX_POLLS_PER_DIVIDER`] × USARTDIV × R, where R is the processor clock divided by the
    /// kernel clock, rounded up, and at least 1 (SPH-DRV-STM32L4-037).
    pub fn polls_per_byte(&self) -> u32 {
        u32::from(self.checked.divider)
            .saturating_mul(TX_POLLS_PER_DIVIDER)
            .saturating_mul(self.checked.ratio)
    }

    /// Reads each configuration register and states whether it equals the value of the start
    /// (SPH-DRV-STM32L4-039). It writes no register and reads no status: the owner decides what a
    /// changed register means.
    ///
    /// @relation(SPH-DRV-STM32L4-039, scope=function)
    pub fn health(&mut self) -> Health {
        let channel = self.checked.channel;
        let selection = channel.selection_of(self.dma.read(DMA_CSELR));
        Health {
            cr1_intact: self.usart.read(CR1) == CR1_VALUE,
            cr2_intact: self.usart.read(CR2) == CR2_VALUE,
            cr3_intact: self.usart.read(CR3) == CR3_VALUE,
            brr_intact: self.usart.read(BRR) == u32::from(self.checked.divider),
            ccr_intact: self.dma.read(channel.ccr) == CCR_VALUE,
            cpar_intact: self.dma.read(channel.cpar) == self.checked.cpar,
            cmar_intact: self.dma.read(channel.cmar) == self.checked.cmar,
            selection_intact: selection == u32::from(self.request),
        }
    }

    /// The events that the driver counted since the start.
    pub fn counts(&self) -> Counts {
        self.counts
    }

    /// USARTDIV, the value of USART_BRR.
    pub fn divider(&self) -> u16 {
        self.checked.divider
    }

    /// Stops the USART and the DMA channel, then gives the registers and the buffer back, so that
    /// no bus master writes the buffer after the release (SPH-DRV-STM32L4-031).
    pub fn release(mut self) -> (U, D, B) {
        self.stop();
        (self.usart, self.dma, self.buffer)
    }
}
