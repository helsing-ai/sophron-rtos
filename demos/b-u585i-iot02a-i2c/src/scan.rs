// @relation(DEMO-U5-IOT-009, SPH-LIB-DEV-056, SPH-LIB-DEV-057, BOARD-U5-IOT-008, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `scan` of the I2C bring-up system of the B-U585I-IOT02A (DEMO-U5-IOT-009). It owns I2C2, scans
//! the bus one time at its start (SPH-LIB-DEV-056), and writes one console line for each address that
//! acknowledged, then one line for each difference from the devices of the board declaration
//! (SPH-LIB-DEV-057):
//!
//! ```text
//! scan: found 0x1e
//! scan: missing 0x5f
//! scan: unexpected 0x10
//! scan: done
//! ```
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
    include!(concat!(env!("OUT_DIR"), "/start_scan.rs"));

    use embedded_io::Write;
    use hs_sophron_demo_b_u585i_iot02a::line::Line;
    use hs_sophron_device_cores::i2c_scan::{Addresses, compare, scan};
    use hs_sophron_io::RemoteWriter;
    use hs_sophron_stm32_i2c::{I2cBus, Timing};
    use hs_sophron_task::{Start, Sys, Task, Timer};

    /// 100 kHz from the kernel clock of 16 MHz (SPH-CHIP-U5-026): RM0456 table 664. A scan reaches
    /// devices that the board declaration does not name, so it uses Standard mode, which each device
    /// accepts.
    const STANDARD_MODE: Timing = Timing {
        prescaler: 3,
        scl_delay: 4,
        sda_delay: 2,
        scl_high: 0x0F,
        scl_low: 0x13,
    };

    pub struct Scan;

    impl Task for Scan {
        type Handles = hs_sophron_task_rt::TaskHandles<ScanHandles, ScanPeripherals>;

        fn run<S: Sys>(
            sys: &S,
            _start: Start,
            _timer: Timer<S>,
            handles: hs_sophron_task_rt::TaskHandles<ScanHandles, ScanPeripherals>,
        ) {
            let devices = handles.peripherals;
            let mut console = RemoteWriter::new(sys, ids::CONSOLE);
            // STANDARD_MODE fits I2C_TIMINGR, so the bus starts.
            let Some(mut bus) = I2cBus::start(devices.i2c2, STANDARD_MODE) else {
                hs_sophron_task_rt::abort()
            };
            let found = scan(&mut bus);
            write_set(&mut console, "scan: found ", &found);
            let declared = [
                devices.imu.address(),
                devices.magnetometer.address(),
                devices.barometer.address(),
                devices.hygrometer.address(),
            ];
            let differences = compare(&found, &declared);
            write_set(&mut console, "scan: missing ", &differences.missing);
            write_set(&mut console, "scan: unexpected ", &differences.unexpected);
            let _ = console.write_all(b"scan: done\n");
            // HA-ALLOW(HA-BOUNDED-LOOP): the task waits for ever after the scan.
            loop {
                let _ = sys.recv(0, false);
            }
        }
    }

    /// Writes one line with `prefix` for each address of `set`.
    fn write_set<S: Sys>(console: &mut RemoteWriter<'_, S>, prefix: &str, set: &Addresses) {
        for address in set.addresses() {
            let mut line = Line::new(prefix);
            line.hex_byte(address);
            let _ = console.write_all(line.end());
        }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
