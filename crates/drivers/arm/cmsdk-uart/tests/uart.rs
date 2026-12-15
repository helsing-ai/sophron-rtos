// @relation(SPH-PORT-030, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the CMSDK UART driver against a model of the device.
#![allow(clippy::unwrap_used, missing_docs, reason = "test code")]

use embedded_io::Write;
use hs_sophron_cmsdk_uart::{BAUDDIV, CTRL, DATA, Registers, STATE, Uart};

/// A device whose transmit buffer is full for `busy` reads of STATE after each byte.
#[derive(Default)]
struct Model {
    writes: Vec<(u32, u32)>,
    busy: u32,
    left: u32,
}

impl Registers for Model {
    fn read(&mut self, offset: u32) -> u32 {
        assert_eq!(offset, STATE);
        if self.left > 0 {
            self.left -= 1;
            return 1;
        }
        0
    }

    fn write(&mut self, offset: u32, value: u32) {
        self.writes.push((offset, value));
        if offset == DATA {
            self.left = self.busy;
        }
    }
}

/// @relation(SPH-PORT-030, scope=function, role=Verifies)
#[test]
fn start_sets_the_divisor_and_enables_the_transmitter() {
    let model = Uart::start(Model::default(), 4).release();
    assert_eq!(
        model.writes,
        [(BAUDDIV, 16), (CTRL, 1)],
        "the divisor is at least 16"
    );
}

/// @relation(SPH-PORT-030, scope=function, role=Verifies)
#[test]
fn each_byte_waits_until_the_buffer_is_free() {
    let mut uart = Uart::start(
        Model {
            busy: 3,
            ..Model::default()
        },
        25,
    );
    uart.write_all(b"ok").unwrap();
    let data: Vec<_> = uart
        .release()
        .writes
        .into_iter()
        .filter(|(offset, _)| *offset == DATA)
        .map(|(_, value)| value)
        .collect();
    assert_eq!(data, [u32::from(b'o'), u32::from(b'k')]);
}
