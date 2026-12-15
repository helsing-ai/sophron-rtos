// @relation(DEMO-U5-IOT-001, DEMO-U5-IOT-002, DEMO-U5-IOT-007, BOARD-U5-IOT-004, SPH-CHIP-U5-018, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `console` of the B-U585I-IOT02A demonstration: it owns USART1, the virtual COM port of the
//! STLINK-V3E, and serves writes to the QM tasks (SPH-PORT-031). One time each second it writes the
//! values of the cells of the safety tasks: the readings of the sensor task, the health record of
//! the sensor task and the count of blink periods (DEMO-U5-IOT-001, DEMO-U5-IOT-007). The base address
//! of USART1 comes from the board declaration, through the generated start code; the chip layer gives
//! the pins and the kernel clock.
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
    include!(concat!(env!("OUT_DIR"), "/start_console.rs"));

    use embedded_io::{ErrorType, Write};
    use hs_sophron_demo_b_u585i_iot02a::line::Line;
    use hs_sophron_demo_b_u585i_iot02a::report::{
        HealthFacts, blink_line, field_line, health_line, humidity_line, imu_line, pressure_line,
    };
    use hs_sophron_io::{CODE_DONE, CODE_UNKNOWN, OP_WRITE};
    use hs_sophron_task::{Incoming, Received, Start, Sys, Task, Timer};
    use hs_sophron_task_rt::Region;

    /// The kernel clock of USART1: HSI16, so BRR is 139 (SPH-CHIP-U5-018).
    const KERNEL_CLOCK: u32 = hs_sophron_chip_stm32u5::USART_KERNEL_HZ;
    const BAUD: u32 = 115_200;
    const CR1: u32 = 0x00;
    const CR1_UE: u32 = 1;
    const CR1_TE: u32 = 1 << 3;
    const BRR: u32 = 0x0C;
    const ISR: u32 = 0x1C;
    const ISR_TXE: u32 = 1 << 7;
    const TDR: u32 = 0x28;
    /// The time between two reports of the cells.
    const REPORT_US: u64 = 1_000_000;

    /// The transmitter of USART1. A line feed goes out as a carriage return and a line feed, so
    /// that a terminal starts each line at its first column.
    struct Usart(Region);

    impl Usart {
        fn start(mut region: Region) -> Usart {
            region.write(CR1, 0);
            region.write(BRR, (KERNEL_CLOCK + BAUD / 2) / BAUD);
            region.write(CR1, CR1_UE | CR1_TE);
            Usart(region)
        }

        fn send(&mut self, byte: u8) {
            // HA-ALLOW(HA-BOUNDED-LOOP): the transmitter empties within one character time.
            while self.0.read(ISR) & ISR_TXE == 0 {}
            self.0.write(TDR, u32::from(byte));
        }

        /// Sends one byte of text; a line feed goes out after a carriage return.
        fn put(&mut self, byte: u8) {
            if byte == b'\n' {
                self.send(b'\r');
            }
            self.send(byte);
        }
    }

    impl ErrorType for Usart {
        type Error = core::convert::Infallible;
    }

    impl Write for Usart {
        fn write(&mut self, bytes: &[u8]) -> Result<usize, Self::Error> {
            for &byte in bytes {
                self.put(byte);
            }
            Ok(bytes.len())
        }

        fn flush(&mut self) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    pub struct Console;

    impl Task for Console {
        type Handles = hs_sophron_task_rt::TaskHandles<ConsoleHandles, ConsolePeripherals>;

        fn run<S: Sys>(
            sys: &S,
            _start: Start,
            mut timer: Timer<S>,
            handles: hs_sophron_task_rt::TaskHandles<ConsoleHandles, ConsolePeripherals>,
        ) {
            let cells = handles.cells;
            let mut usart = Usart::start(handles.peripherals.usart1);
            let _ = usart.write_all(b"\nconsole: Sophron on the B-U585I-IOT02A\n");
            let mut deadline = sys.now_us().saturating_add(REPORT_US);
            timer.arm(deadline);
            // HA-ALLOW(HA-BOUNDED-LOOP): the console serves for as long as the system runs.
            loop {
                deadline = take_one(sys, &mut timer, &mut usart, &cells, deadline);
            }
        }
    }

    /// Takes one request or one timer notification, and gives the deadline of the next report.
    fn take_one<S: Sys>(
        sys: &S,
        timer: &mut Timer<S>,
        usart: &mut Usart,
        cells: &ConsoleHandles,
        deadline: u64,
    ) -> u64 {
        let received = sys.recv(timer.bit(), true);
        if let Received::Request(request) = received {
            serve(sys, usart, &request);
            return deadline;
        }
        report(usart, cells);
        let next = deadline.saturating_add(REPORT_US);
        timer.arm(next);
        next
    }

    /// Writes the payload of a write request and replies; another request gets [`CODE_UNKNOWN`]
    /// (SPH-PORT-031).
    fn serve<S: Sys>(sys: &S, usart: &mut Usart, request: &Incoming) {
        let mut code = CODE_UNKNOWN;
        if request.op == OP_WRITE {
            let bytes = request.payload.as_slice().unwrap_or(&[]);
            let _ = usart.write_all(bytes);
            code = CODE_DONE;
        }
        let _ = sys.reply(request.sender, code, &[]);
    }

    /// Writes one line.
    fn send(usart: &mut Usart, mut line: Line) {
        let _ = usart.write_all(line.end());
    }

    /// Writes the values of the cells of the safety tasks.
    fn report(usart: &mut Usart, cells: &ConsoleHandles) {
        if let Some((readings, _)) = cells.readings_reader.read() {
            send(usart, imu_line(&readings));
            send(usart, field_line(&readings));
            send(usart, pressure_line(&readings));
            send(usart, humidity_line(&readings));
        }
        if let Some((record, _)) = cells.health_record_reader.read() {
            let entry = record.entry(ids::SENSORS);
            send(
                usart,
                health_line(HealthFacts {
                    word: entry.word,
                    failures: entry.failures,
                    reported: entry.reported,
                }),
            );
        }
        if let Some((periods, _)) = cells.blinks_reader.read() {
            send(usart, blink_line(periods));
        }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
