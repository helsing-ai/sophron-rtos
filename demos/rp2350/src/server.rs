// @relation(DEMO-RP2350-007, SPH-MC-011, SPH-MC-013, SPH-PORT-056, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `server` of the RP2350 demonstration, on core 0 (DEMO-RP2350-007): it wakes on the doorbell
//! of core 1, reads each new entry of the `results` ring without blocking, and checks it. Core 1 can
//! write each byte of SRAM8, so the server treats each entry as input from outside its domain
//! (SPH-MC-013). It reports the counts of good and bad entries on the console.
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
    include!(concat!(env!("OUT_DIR"), "/start_server.rs"));

    use embedded_io::Write;
    use hs_sophron_cell::RingRead;
    use hs_sophron_io::RemoteWriter;
    use hs_sophron_task::{Start, Sys, Task, Timer};

    /// The number of entries between two reports.
    const REPORT_EVERY: u32 = 10;
    /// The bound of the reads of the ring for one doorbell: the slots of the ring and a retry each.
    const READS_PER_BELL: usize = 32;

    /// The counts of the entries.
    #[derive(Default)]
    struct Counts {
        good: u32,
        bad: u32,
        retries: u32,
    }

    /// Tells whether `value` is an entry of the compute task: the complement of its low half in its
    /// high half.
    fn is_entry(value: u32) -> bool {
        let low = value & 0xffff;
        value >> 16 == !low & 0xffff
    }

    /// Reads each new entry of the ring, within a bound.
    fn drain(ring: &mut hs_sophron_cell::RingReader<'static, u32, 1, 16>, counts: &mut Counts) {
        for _ in 0..READS_PER_BELL {
            let read = ring.read();
            if let RingRead::Retry = read {
                counts.retries = counts.retries.saturating_add(1);
                continue;
            }
            let RingRead::Value(value) = read else {
                return;
            };
            let count = if is_entry(value) {
                &mut counts.good
            } else {
                &mut counts.bad
            };
            *count = count.saturating_add(1);
        }
    }

    pub struct Server;

    impl Task for Server {
        type Handles = hs_sophron_task_rt::TaskHandles<ServerHandles, ServerPeripherals>;

        fn run<S: Sys>(
            sys: &S,
            start: Start,
            timer: Timer<S>,
            handles: hs_sophron_task_rt::TaskHandles<ServerHandles, ServerPeripherals>,
        ) {
            run_server(sys, start, timer, handles)
        }
    }

    /// The body of [`Server`].
    fn run_server<S: Sys>(
        sys: &S,
        _start: Start,
        _timer: Timer<S>,
        handles: hs_sophron_task_rt::TaskHandles<ServerHandles, ServerPeripherals>,
    ) {
        let mut ring = handles.cells.results_reader;
        let mut console = RemoteWriter::new(sys, ids::CONSOLE);
        let mut counts = Counts::default();
        let mut reported: u32 = 0;
        let _ = console.write_all(b"server: waits for the doorbell of core 1\n");
        // HA-ALLOW(HA-BOUNDED-LOOP): the server serves for as long as the system runs.
        loop {
            sys.unmask_irq(ids::IRQ_64);
            let _ = sys.recv(ids::IRQ_64_BIT, false);
            drain(&mut ring, &mut counts);
            if counts.good.saturating_sub(reported) < REPORT_EVERY {
                continue;
            }
            reported = counts.good;
            let mut line = Line::new(b"server: entries from core 1, good ");
            line.decimal(counts.good);
            line.text(b", bad ");
            line.decimal(counts.bad);
            line.text(b", lost ");
            line.decimal(u32::try_from(ring.lost()).unwrap_or(u32::MAX));
            line.text(b", retries ");
            line.decimal(counts.retries);
            line.text(b"\n");
            let _ = console.write_all(line.bytes());
        }
    }

    /// One line of text with decimal numbers, with no allocation.
    struct Line {
        bytes: [u8; 96],
        length: usize,
    }

    impl Line {
        fn new(text: &[u8]) -> Line {
            let mut line = Line {
                bytes: [0; 96],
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
                self.text(&[b'0'.saturating_add(u8::try_from(digit).unwrap_or(0))]);
                power = power.checked_div(10).unwrap_or(0);
            }
        }

        fn bytes(&self) -> &[u8] {
            self.bytes.get(..self.length).unwrap_or(&[])
        }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
