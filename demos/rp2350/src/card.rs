// @relation(DEMO-RP2350-004, BOARD-PIZERO-002, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `card` of the RP2350 demonstration (DEMO-RP2350-004, DEMO-RP2350-005): it starts the TF card
//! in SPI mode on SPI1 with the PL022 driver and the SPI mode of the SD protocol core, reads block 0,
//! and writes what it found through the console task. It then serves the blocks of the card to the
//! USB task as a block driver task (SPH-PORT-036), with the card as a split-phase device
//! (SPH-LIB-SD-006).
//!
//! The task owns SPI1 and the window of control registers of GPIO40 to GPIO43. It drives the chip
//! select, GPIO43, through the output override of its control register.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![allow(missing_docs, reason = "Baseline profile demonstration task")]

/// The image; it exists for the target only.
#[cfg(target_os = "none")]
mod image {
    #[allow(
        dead_code,
        reason = "the declarations of the whole system; each task uses part"
    )]
    mod declarations {
        include!(concat!(env!("OUT_DIR"), "/declarations.rs"));
    }
    use declarations::*;
    include!(concat!(env!("OUT_DIR"), "/start_card.rs"));

    use core::convert::Infallible;
    use embedded_hal::digital::{ErrorType, OutputPin};
    use embedded_hal::spi::MODE_0;
    use embedded_io::Write;
    use hs_sophron_block_device::{A4, Aligned, Progress, SplitDevice};
    use hs_sophron_io::RemoteWriter;
    use hs_sophron_io::block::BlockServer;
    use hs_sophron_pl022_spi::{Clock, Spi};
    use hs_sophron_sd::spi::{SpiInit, SpiStep};
    use hs_sophron_sd::spi_card::{PAUSE_US, SpiCard, SpiLink};
    use hs_sophron_sd::{Card as SdCard, Error};
    use hs_sophron_task::{BlockBufferGrant, Received, Start, Sys, Task, Timer};
    use hs_sophron_task_rt::{DmaBuffer, Region};

    /// clk_peri runs from PLL_USB at 48 MHz, because the manifest gives the USB controller to a
    /// task (SPH-CHIP-RP2350-011).
    const PERIPHERAL_HZ: u32 = 48_000_000;
    /// The offset of GPIO43_CTRL in the window of GPIO40 to GPIO43, and its values: the SIO
    /// function with the output enable and the output forced high or low.
    const SELECT_CTRL: u32 = 0x1c;
    const SELECT_HIGH: u32 = 5 | (3 << 14) | (3 << 12);
    const SELECT_LOW: u32 = 5 | (3 << 14) | (2 << 12);

    /// The chip select of the card, GPIO43, through the output override of its control register.
    struct Select(Region);

    impl ErrorType for Select {
        type Error = Infallible;
    }

    impl OutputPin for Select {
        fn set_low(&mut self) -> Result<(), Infallible> {
            self.0.write(SELECT_CTRL, SELECT_LOW);
            Ok(())
        }

        fn set_high(&mut self) -> Result<(), Infallible> {
            self.0.write(SELECT_CTRL, SELECT_HIGH);
            Ok(())
        }
    }

    type Link = SpiLink<Spi<Region>, Select>;

    /// The clock for the identification, 400 kHz or less, and for the data transfer, 25 MHz or
    /// less: 24 MHz from clk_peri.
    fn clocks() -> Option<(Clock, Clock)> {
        Some((
            Clock::at_most(PERIPHERAL_HZ, 400_000)?,
            Clock::at_most(PERIPHERAL_HZ, 25_000_000)?,
        ))
    }

    /// Runs the initialisation of the card in SPI mode to its end (SPH-LIB-SD-004).
    fn start<S: Sys>(link: &mut Link, timer: &mut Timer<S>, fast: Clock) -> Result<SdCard, Error> {
        link.power_up().map_err(Error::Link)?;
        let (mut init, mut step) = SpiInit::start();
        // HA-ALLOW(HA-BOUNDED-LOOP): the machine ends after a bounded number of steps.
        loop {
            step = match step {
                SpiStep::Command(command) => init.answer(link.answer(&command)),
                SpiStep::Pause(us) => {
                    timer.delay_us(us);
                    init.resume()
                }
                SpiStep::Fast => {
                    link.bus_mut().set_clock(fast);
                    init.resume()
                }
                SpiStep::Done(result) => return result,
            };
        }
    }

    /// Reads block 0 through the split-phase device, and reports its boot signature and its first
    /// partition.
    fn report_block_zero<S: Sys>(
        card: &mut SpiCard<Spi<Region>, Select>,
        timer: &mut Timer<S>,
        console: &mut RemoteWriter<'_, S>,
    ) {
        let mut block = Aligned::<A4, [u8; 512]>([0; 512]);
        let _ = card.start_read(0);
        // HA-ALLOW(HA-BOUNDED-LOOP): the device ends each read within its time-out.
        let result = loop {
            match card.progress() {
                Progress::Done(result) => break result,
                Progress::Wait(us) => timer.delay_us(us),
                Progress::Busy | Progress::Idle => break Err(Error::BadResponse),
            }
        };
        if let Err(error) = result {
            let _ = console.write_all(error_line(error));
            return;
        }
        card.take_read(&mut block);
        let found = card.card();
        let mut line = Line::new(b"card: block 0 read, high capacity ");
        line.decimal(u32::from(found.high_capacity));
        line.text(b", blocks ");
        line.decimal(u32::try_from(found.blocks).unwrap_or(u32::MAX));
        line.text(b", signature ");
        line.hex(u32::from(u16::from_le_bytes([block[510], block[511]])));
        let entry = &block[446..462];
        line.text(b", partition 1 type ");
        line.hex(u32::from(entry[4]));
        line.text(b" first LBA ");
        line.decimal(u32::from_le_bytes([
            entry[8], entry[9], entry[10], entry[11],
        ]));
        line.send(console);
    }

    fn error_line(error: Error) -> &'static [u8] {
        if let Error::NoCard = error {
            return b"card: no card\n";
        }
        if let Error::NotReady = error {
            return b"card: not ready\n";
        }
        if let Error::BadResponse = error {
            return b"card: bad response\n";
        }
        if let Error::Card(_) = error {
            return b"card: card status error\n";
        }
        if let Error::OutOfRange = error {
            return b"card: block out of range\n";
        }
        b"card: link error\n"
    }

    /// The digits of a decimal and a hexadecimal number.
    const DIGITS: &[u8; 16] = b"0123456789abcdef";

    /// One line of text with numbers, with no allocation.
    struct Line {
        bytes: [u8; 120],
        length: usize,
    }

    impl Line {
        fn new(text: &[u8]) -> Line {
            let mut line = Line {
                bytes: [0; 120],
                length: 0,
            };
            line.text(text);
            line
        }

        /// Adds `text`; the bytes past the end of the line are dropped.
        fn text(&mut self, text: &[u8]) {
            let room = self.bytes.len().saturating_sub(self.length);
            let count = text.len().min(room);
            let end = self.length.saturating_add(count);
            let (Some(slots), Some(part)) =
                (self.bytes.get_mut(self.length..end), text.get(..count))
            else {
                return;
            };
            slots.copy_from_slice(part);
            self.length = end;
        }

        /// Writes `value` in decimal, from the highest power of ten down.
        fn decimal(&mut self, value: u32) {
            let mut power: u32 = 1_000_000_000;
            // Pass over the leading zeros; the last digit is written for each value.
            while power > 1 && value < power {
                power = power.checked_div(10).unwrap_or(0);
            }
            while power > 0 {
                let digit = value
                    .checked_div(power)
                    .unwrap_or(0)
                    .checked_rem(10)
                    .unwrap_or(0);
                self.text(&[DIGITS.get(digit as usize).copied().unwrap_or(b'?')]);
                power = power.checked_div(10).unwrap_or(0);
            }
        }

        fn hex(&mut self, value: u32) {
            self.text(b"0x");
            for shift in (0..8u32).rev() {
                let nibble = value.checked_shr(shift.saturating_mul(4)).unwrap_or(0) & 0xf;
                self.text(&[DIGITS.get(nibble as usize).copied().unwrap_or(b'?')]);
            }
        }

        fn send<S: Sys>(&mut self, console: &mut RemoteWriter<'_, S>) {
            self.text(b"\n");
            let _ = console.write_all(self.bytes.get(..self.length).unwrap_or(&[]));
        }
    }

    /// Serves the card to the USB task through the block buffer that the two tasks share
    /// (SPH-PORT-036, SPH-PORT-053). The server starts each operation and asks for its progress
    /// when the timer that the device asked for expires (SPH-PORT-051).
    fn serve<S: Sys>(
        sys: &S,
        timer: &mut Timer<S>,
        card: SpiCard<Spi<Region>, Select>,
        blocks: DmaBuffer,
    ) -> ! {
        let [grant]: [BlockBufferGrant; 1] = ids::BLOCK_BUFFERS_CARD;
        let mut server: BlockServer<_, DmaBuffer, 512, 1, 1> =
            BlockServer::new(card, ids::BLOCK_CLIENTS_CARD, [(grant, blocks)]);
        // HA-ALLOW(HA-BOUNDED-LOOP): a driver task serves for as long as the system runs.
        loop {
            // The card has no interrupt, so the timer wakes the task while an operation runs: after
            // the pause that the card asked for, or after the pause of a progress question when the
            // server started the next block of a request and has not asked about it (SPH-PORT-051).
            let pause = server.wake_after();
            let busy = server.busy();
            if let Some(us) = pause.or(busy.then_some(PAUSE_US)) {
                timer.arm(sys.now_us().saturating_add(u64::from(us)));
            }
            let received = sys.recv(timer.bit(), true);
            if let Received::Request(request) = received {
                server.handle(sys, &request);
            }
            server.poll(sys);
        }
    }

    pub struct Card;

    impl Task for Card {
        type Handles = hs_sophron_task_rt::TaskHandles<CardHandles, CardPeripherals>;

        fn run<S: Sys>(
            sys: &S,
            _start: Start,
            mut timer: Timer<S>,
            handles: hs_sophron_task_rt::TaskHandles<CardHandles, CardPeripherals>,
        ) {
            let mut console = RemoteWriter::new(sys, ids::CONSOLE);
            let peripherals = handles.peripherals;
            let Some((identification, fast)) = clocks() else {
                return;
            };
            let mut link = SpiLink::new(
                Spi::start(peripherals.spi1, MODE_0, identification),
                Select(peripherals.gpio40_43),
            );
            match start(&mut link, &mut timer, fast) {
                Ok(found) => {
                    let mut card = SpiCard::new(link, found);
                    report_block_zero(&mut card, &mut timer, &mut console);
                    serve(sys, &mut timer, card, peripherals.usb_blocks)
                }
                Err(error) => {
                    let _ = console.write_all(error_line(error));
                }
            }
            // HA-ALLOW(HA-BOUNDED-LOOP): a task with no card waits for ever.
            loop {
                let _ = sys.recv(0, false);
            }
        }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
