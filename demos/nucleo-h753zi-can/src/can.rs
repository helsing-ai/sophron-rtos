// @relation(DEMO-NUCLEO-H7-014, BOARD-NUCLEO-H7-012, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `can` of the CAN self-test system of the NUCLEO-H753ZI (DEMO-NUCLEO-H7-014). It owns the FDCAN
//! block and runs the internal loopback self-test of the FDCAN driver on FDCAN1:
//!
//! 1. classic CAN at 500 kbit/s: a frame that a filter accepts comes back, and a frame that no filter
//!    accepts does not;
//! 2. CAN FD at 500 kbit/s with a data phase of 2 Mbit/s: a frame of 64 bytes with bit rate switching
//!    comes back.
//!
//! It writes the value of FDCAN_CCU_CCFG after reset, the result of each step and the error counters
//! after the tests to the console. The board has no CAN transceiver, so the internal loopback is the
//! only path, and FDCAN_TX stays recessive.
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
    include!(concat!(env!("OUT_DIR"), "/start_can.rs"));

    use embedded_io::Write;
    use hs_sophron_io::RemoteWriter;
    use hs_sophron_stm32h7_fdcan::{
        BitTiming, Config, Error, Fdcan, Filter, Frame, Id, Instance, MAX_FILTERS, Mode, RamRange,
    };
    use hs_sophron_task::{Start, Sys, Task, Timer};
    use hs_sophron_task_rt::Region;

    /// The FDCAN kernel clock: HSE, the 8 MHz MCO output of the ST-LINK (BOARD-NUCLEO-H7-002,
    /// SPH-CHIP-H7-041).
    const KERNEL_HZ: u32 = 8_000_000;
    /// FDCAN_CCU_CCFG: the clock calibration unit is at offset 0x800 of the block, and CCFG at 0x04 of
    /// the unit (RM0433, table 8 and section 56.7.2).
    const CCU_CCFG: u32 = 0x804;
    /// The identifiers that the filters accept, and one that they do not.
    const ACCEPTED: u32 = 0x123;
    const ACCEPTED_EXTENDED: u32 = 0x1ABC_0001;
    const REJECTED: u32 = 0x200;

    /// The FDCAN block and the console of the task.
    struct Bench<'a, S: Sys> {
        block: Region,
        console: RemoteWriter<'a, S>,
    }

    /// A console line under construction. The coding standard forbids `core::fmt`.
    struct Line {
        bytes: [u8; 96],
        length: usize,
    }

    impl Line {
        fn new(text: &str) -> Line {
            let mut line = Line {
                bytes: [0; 96],
                length: 0,
            };
            line.text(text);
            line
        }

        fn byte(&mut self, byte: u8) -> &mut Line {
            if let Some(slot) = self.bytes.get_mut(self.length) {
                *slot = byte;
                self.length += 1;
            }
            self
        }

        fn text(&mut self, text: &str) -> &mut Line {
            for byte in text.bytes() {
                self.byte(byte);
            }
            self
        }

        fn decimal(&mut self, value: u32) -> &mut Line {
            let (digits, count) = decimal_digits(value);
            for index in (0..count).rev() {
                self.byte(digits[index]);
            }
            self
        }

        fn hex(&mut self, value: u32) -> &mut Line {
            self.text("0x");
            for shift in (0..8).rev() {
                self.byte(hex_digit(value >> (shift * 4)));
            }
            self
        }

        fn send<S: Sys>(&mut self, console: &mut RemoteWriter<'_, S>) {
            self.byte(b'\n');
            let _ = console.write_all(&self.bytes[..self.length]);
        }
    }

    pub struct Can;

    impl Task for Can {
        type Handles = hs_sophron_task_rt::TaskHandles<CanHandles, CanPeripherals>;

        fn run<S: Sys>(
            sys: &S,
            _start: Start,
            _timer: Timer<S>,
            handles: hs_sophron_task_rt::TaskHandles<CanHandles, CanPeripherals>,
        ) {
            let mut bench = Bench {
                block: handles.peripherals.fdcan,
                console: RemoteWriter::new(sys, ids::CONSOLE),
            };
            let ccfg = bench.block.read(CCU_CCFG);
            Line::new("can: CCU_CCFG ")
                .hex(ccfg)
                .send(&mut bench.console);
            let classic_ok = bench.classic();
            let fd_ok = bench.fd();
            let line: &[u8] = if classic_ok && fd_ok {
                b"can: each self-test passed\n"
            } else {
                b"can: a self-test failed\n"
            };
            let _ = bench.console.write_all(line);
        }
    }

    /// Gives the decimal digits of `value`, the lowest first, and their number.
    fn decimal_digits(value: u32) -> ([u8; 10], usize) {
        let mut digits = [0_u8; 10];
        let mut count = 0;
        let mut rest = value;
        for slot in digits.iter_mut() {
            *slot = b'0' + u8::try_from(rest % 10).unwrap_or(0);
            count += 1;
            rest /= 10;
            if rest == 0 {
                break;
            }
        }
        (digits, count)
    }

    /// Gives the hexadecimal digit of the low four bits of `value`.
    fn hex_digit(value: u32) -> u8 {
        let nibble = u8::try_from(value & 0xF).unwrap_or(0);
        if nibble < 10 {
            return b'0' + nibble;
        }
        b'a' + nibble - 10
    }

    /// The filters of both tests: one standard identifier and one extended identifier.
    fn filters() -> [Filter; MAX_FILTERS] {
        let mut filters = [Filter {
            extended: false,
            id: ACCEPTED,
            mask: 0x7FF,
        }; MAX_FILTERS];
        filters[1] = Filter {
            extended: true,
            id: ACCEPTED_EXTENDED,
            mask: 0x1FFF_FFFF,
        };
        filters
    }

    fn config(mode: Mode, nominal: BitTiming) -> Config {
        Config {
            instance: Instance::Fdcan1,
            mode,
            nominal,
            filters: filters(),
            filter_count: 2,
            ram: RamRange {
                start: 0,
                words: 256,
            },
            rx_elements: 4,
            tx_elements: 2,
        }
    }

    fn outcome(error: Option<Error>) -> &'static str {
        let Some(error) = error else {
            return "ok";
        };
        match error {
            Error::Timing => "timing",
            Error::Layout => "layout",
            Error::Filter => "filter",
            Error::Timeout => "timeout",
            Error::Configuration => "configuration",
            Error::Offline => "offline",
            Error::Full => "full",
            Error::Format => "format",
            Error::Controller => "controller",
            Error::NotBusOff => "not-bus-off",
            Error::LoopbackMissing => "missing",
            Error::LoopbackDiffers => "differs",
        }
    }

    impl<S: Sys> Bench<'_, S> {
        /// Starts FDCAN1 with `config` and writes the result as `label start`.
        fn start(&mut self, label: &str, config: &Config) -> Option<Fdcan> {
            let started = Fdcan::start(&mut self.block, config);
            Line::new("can: ")
                .text(label)
                .text(" start ")
                .text(outcome(started.err()))
                .send(&mut self.console);
            started.ok()
        }

        /// Runs the self-test with `frame`, writes the result as `label`, and tells whether it is
        /// `expected`.
        fn check(
            &mut self,
            fdcan: &Fdcan,
            label: &str,
            frame: &Frame,
            expected: Option<Error>,
        ) -> bool {
            let result = fdcan.self_test(&mut self.block, frame).err();
            let verdict = if result == expected { "pass" } else { "FAIL" };
            Line::new("can: ")
                .text(label)
                .text(" ")
                .text(outcome(result))
                .text(" ")
                .text(verdict)
                .send(&mut self.console);
            result == expected
        }

        fn classic(&mut self) -> bool {
            let Some(nominal) = BitTiming::nominal(KERNEL_HZ, 500_000, 875) else {
                let _ = self.console.write_all(b"can: classic timing refused\n");
                return false;
            };
            let Some(fdcan) = self.start("classic", &config(Mode::Classic, nominal)) else {
                return false;
            };
            let (Some(accepted), Some(rejected)) = (Id::standard(ACCEPTED), Id::standard(REJECTED))
            else {
                return false;
            };
            let (Some(frame), Some(other)) = (
                Frame::classic(accepted, &[0xA5, 0x5A, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06]),
                Frame::classic(rejected, &[0x77]),
            ) else {
                return false;
            };
            let looped = self.check(&fdcan, "classic loopback", &frame, None);
            let filtered = self.check(
                &fdcan,
                "classic rejected-id",
                &other,
                Some(Error::LoopbackMissing),
            );
            self.report_health(&fdcan, "classic");
            looped && filtered
        }

        fn fd(&mut self) -> bool {
            let (Some(nominal), Some(data)) = (
                BitTiming::nominal(KERNEL_HZ, 500_000, 875),
                BitTiming::data(KERNEL_HZ, 2_000_000, 750),
            ) else {
                let _ = self.console.write_all(b"can: fd timing refused\n");
                return false;
            };
            let Some(fdcan) = self.start("fd", &config(Mode::FdSwitched(data), nominal)) else {
                return false;
            };
            let mut bytes = [0_u8; 64];
            for (index, byte) in bytes.iter_mut().enumerate() {
                *byte = u8::try_from(index).unwrap_or(0) ^ 0x3C;
            }
            let Some(id) = Id::extended(ACCEPTED_EXTENDED) else {
                return false;
            };
            let Some(frame) = Frame::fd(id, true, &bytes) else {
                return false;
            };
            let looped = self.check(&fdcan, "fd-brs-64 loopback", &frame, None);
            self.report_health(&fdcan, "fd");
            looped
        }

        fn report_health(&mut self, fdcan: &Fdcan, label: &str) {
            let health = fdcan.health(&mut self.block);
            Line::new("can: ")
                .text(label)
                .text(" health tec ")
                .decimal(u32::from(health.transmit_errors))
                .text(" rec ")
                .decimal(u32::from(health.receive_errors))
                .text(" passive ")
                .decimal(u32::from(health.error_passive))
                .text(" bus-off ")
                .decimal(u32::from(health.bus_off))
                .text(" lec ")
                .decimal(u32::from(health.last_error))
                .text(" flags ")
                .hex(health.flags)
                .send(&mut self.console);
        }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
