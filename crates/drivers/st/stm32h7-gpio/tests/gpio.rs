// @relation(SPH-DRV-STM32H7-058, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the GPIO port driver against a model of the registers of one port.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_safe_io::gpio::Port;
use hs_sophron_stm32h7_gpio::{BSRR, GpioPort, MODER, OTYPER, Registers};
use hs_sophron_task::OutputType;

/// A model of the registers: their values, and each write in order.
#[derive(Default)]
struct Model {
    moder: u32,
    otyper: u32,
    writes: Vec<(u32, u32)>,
}

impl Registers for Model {
    fn read(&mut self, offset: u32) -> u32 {
        match offset {
            MODER => self.moder,
            OTYPER => self.otyper,
            other => panic!("the driver reads only MODER and OTYPER, not 0x{other:x}"),
        }
    }

    fn write(&mut self, offset: u32, value: u32) {
        self.writes.push((offset, value));
        match offset {
            MODER => self.moder = value,
            OTYPER => self.otyper = value,
            BSRR => {}
            other => panic!("the driver writes only MODER, OTYPER and BSRR, not 0x{other:x}"),
        }
    }
}

/// @relation(SPH-DRV-STM32H7-058, scope=function, role=Verifies)
#[test]
fn a_port_has_16_pins() {
    assert_eq!(GpioPort::new(Model::default()).pin_count(), 16);
}

/// The level comes first, then the output type, then the mode; each other pin keeps its fields.
/// @relation(SPH-DRV-STM32H7-058, scope=function, role=Verifies)
#[test]
fn an_output_gets_its_level_then_its_type_then_its_mode() {
    for (output, otyper) in [
        (OutputType::PushPull, !(1 << 5)),
        (OutputType::OpenDrain, 0xFFFF_FFFF),
    ] {
        // Each pin starts in analogue mode (0b11), and each output type bit set.
        let mut port = GpioPort::new(Model {
            moder: 0xFFFF_FFFF,
            otyper: 0xFFFF_FFFF,
            writes: Vec::new(),
        });
        port.configure_output(5, true, output);
        let model = port.release();
        assert_eq!(
            model.writes,
            [(BSRR, 1 << 5), (OTYPER, otyper), (MODER, !(0b10 << 10)),],
            "{output:?}"
        );
    }
}

/// @relation(SPH-DRV-STM32H7-058, scope=function, role=Verifies)
#[test]
fn a_level_change_writes_bsrr_only() {
    let mut port = GpioPort::new(Model::default());
    port.set(15, false);
    port.set(0, true);
    assert_eq!(port.release().writes, [(BSRR, 1 << 31), (BSRR, 1)]);
}

/// Each output type of the task interface has its bit value. The `match` has no wildcard, so a new
/// type fails to compile here until the driver serves it.
/// @relation(SPH-DRV-STM32H7-058, scope=function, role=Verifies)
#[test]
fn each_output_type_has_its_otyper_bit() {
    for output in [OutputType::PushPull, OutputType::OpenDrain] {
        let expected = match output {
            OutputType::PushPull => 0,
            OutputType::OpenDrain => 1 << 3,
        };
        let mut port = GpioPort::new(Model::default());
        port.configure_output(3, false, output);
        assert_eq!(port.release().otyper, expected, "{output:?}");
    }
}

/// A pin number of 16 or more names no pin: a BSRR write of bit 16 would set pin 0 low.
/// @relation(SPH-DRV-STM32H7-058, scope=function, role=Verifies)
#[test]
fn a_pin_outside_the_port_writes_no_register() {
    for pin in [16, 17, 31, 32, u8::MAX] {
        let mut port = GpioPort::new(Model::default());
        port.configure_output(pin, true, OutputType::OpenDrain);
        port.set(pin, false);
        port.set(pin, true);
        assert!(port.release().writes.is_empty(), "pin {pin}");
    }
}
