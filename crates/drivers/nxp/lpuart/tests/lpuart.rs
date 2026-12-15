// @relation(SPH-DRV-LPUART-001, SPH-DRV-LPUART-002, SPH-DRV-LPUART-003, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the LPUART driver against a model of the device.
#![allow(clippy::unwrap_used, missing_docs, reason = "test code")]

use embedded_io::{Read, ReadReady, Write};
use hs_sophron_lpuart::{
    BAUD, CTRL, CTRL_RE, CTRL_RIE, CTRL_TE, DATA, Error, Registers, STAT, STAT_FE, STAT_NF,
    STAT_OR, STAT_PF, STAT_RDRF, STAT_TDRE, Setting, Uart,
};
use std::collections::VecDeque;

/// A device whose transmit buffer is busy for `busy` reads of STAT after each byte, and which holds
/// the bytes of `received` with the error flags of `flags`.
#[derive(Default)]
struct Model {
    writes: Vec<(u32, u32)>,
    busy: u32,
    left: u32,
    received: VecDeque<u8>,
    flags: u32,
}

impl Registers for Model {
    fn read(&mut self, offset: u32) -> u32 {
        if offset == DATA {
            return u32::from(self.received.pop_front().unwrap_or(0));
        }
        assert_eq!(offset, STAT);
        let mut status = self.flags;
        if !self.received.is_empty() {
            status |= STAT_RDRF;
        }
        if self.left > 0 {
            self.left -= 1;
        } else {
            status |= STAT_TDRE;
        }
        status
    }

    fn write(&mut self, offset: u32, value: u32) {
        self.writes.push((offset, value));
        if offset == DATA {
            self.left = self.busy;
        }
        if offset == STAT {
            self.flags &= !value;
        }
    }
}

const SETTING: Setting = Setting {
    oversampling: 16,
    divider: 13,
};

/// @relation(SPH-DRV-LPUART-001, scope=function, role=Verifies)
#[test]
fn start_sets_the_baud_with_the_port_off_and_then_enables_it() {
    let uart = Uart::start(
        Model::default(),
        Setting {
            oversampling: 10,
            divider: 52,
        },
    );
    let writes = uart.release().writes;
    assert_eq!(
        writes,
        [(CTRL, 0), (BAUD, (9 << 24) | 52), (CTRL, CTRL_TE | CTRL_RE)],
        "OSR holds the ratio minus one; 8N1 is the reset format"
    );
}

/// @relation(SPH-DRV-LPUART-001, scope=function, role=Verifies)
#[test]
fn each_byte_goes_to_the_data_register_when_the_buffer_is_empty() {
    let mut uart = Uart::start(
        Model {
            busy: 3,
            ..Model::default()
        },
        SETTING,
    );
    uart.write_all(b"ok").unwrap();
    uart.flush().unwrap();
    let data: Vec<u32> = uart
        .release()
        .writes
        .into_iter()
        .filter(|(offset, _)| *offset == DATA)
        .map(|(_, value)| value)
        .collect();
    assert_eq!(data, [u32::from(b'o'), u32::from(b'k')]);
}

/// @relation(SPH-DRV-LPUART-001, scope=function, role=Verifies)
#[test]
fn a_read_gives_the_received_bytes_and_stops_when_none_is_left() {
    let mut uart = Uart::start(
        Model {
            received: VecDeque::from(b"ps\r".to_vec()),
            ..Model::default()
        },
        SETTING,
    );
    assert_eq!(uart.read_ready(), Ok(true));
    let mut buffer = [0u8; 8];
    assert_eq!(uart.read(&mut buffer), Ok(3));
    assert_eq!(&buffer[..3], b"ps\r");
    assert_eq!(uart.read_ready(), Ok(false));
}

/// @relation(SPH-DRV-LPUART-001, scope=function, role=Verifies)
#[test]
fn the_owner_can_enable_and_disable_the_receive_interrupt() {
    let mut uart = Uart::start(Model::default(), SETTING);
    uart.listen(true);
    uart.listen(false);
    let writes = uart.release().writes;
    assert_eq!(
        &writes[3..],
        [
            (CTRL, CTRL_TE | CTRL_RE | CTRL_RIE),
            (CTRL, CTRL_TE | CTRL_RE)
        ]
    );
}

/// @relation(SPH-DRV-LPUART-001, scope=function, role=Verifies)
#[test]
fn a_setting_for_a_clock_and_a_baud_rate() {
    let setting = Setting::for_baud(60_000_000, 115_200).unwrap();
    assert_eq!(
        setting.oversampling * setting.divider,
        520,
        "the product with the smallest error: +0.16 %"
    );
    assert_eq!(
        setting.oversampling, 26,
        "of equal errors, the largest oversampling"
    );
    let reset = Setting::for_baud(24_000_000, 115_200).unwrap();
    assert_eq!(reset.oversampling * reset.divider, 208);
    assert_eq!(
        Setting::for_baud(1_000, 115_200),
        None,
        "no divider of at least 1"
    );
}

/// @relation(SPH-DRV-LPUART-002, scope=function, role=Verifies)
#[test]
fn a_transmitter_that_never_frees_its_buffer_gives_an_error() {
    let mut uart = Uart::start(
        Model {
            busy: u32::MAX,
            ..Model::default()
        },
        SETTING,
    );
    assert_eq!(uart.write(b"a"), Ok(1), "the first byte goes out");
    assert_eq!(
        uart.write(b"b"),
        Err(Error::Timeout),
        "the buffer stays busy"
    );
    assert_eq!(uart.flush(), Err(Error::Timeout));
}

/// @relation(SPH-DRV-LPUART-002, scope=function, role=Verifies)
#[test]
fn a_read_with_no_data_gives_an_error() {
    let mut uart = Uart::start(Model::default(), SETTING);
    let mut buffer = [0u8; 4];
    assert_eq!(uart.read(&mut buffer), Err(Error::Timeout));
}

/// @relation(SPH-DRV-LPUART-003, scope=function, role=Verifies)
#[test]
fn each_receive_error_is_reported_and_cleared() {
    for (flag, error) in [
        (STAT_OR, Error::Overrun),
        (STAT_FE, Error::Framing),
        (STAT_NF, Error::Noise),
        (STAT_PF, Error::Parity),
    ] {
        let mut uart = Uart::start(
            Model {
                received: VecDeque::from(b"x".to_vec()),
                flags: flag,
                ..Model::default()
            },
            SETTING,
        );
        let mut buffer = [0u8; 4];
        assert_eq!(uart.read(&mut buffer), Err(error), "{error:?}");
        assert_eq!(uart.read(&mut buffer), Ok(1), "the next read receives");
        let model = uart.release();
        assert!(model.writes.contains(&(STAT, flag)), "{error:?} is cleared");
    }
}
