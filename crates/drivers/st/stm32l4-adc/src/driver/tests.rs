// @relation(SPH-DRV-STM32L4-060, SPH-DRV-STM32L4-062, SPH-DRV-STM32L4-063, SPH-DRV-STM32L4-068, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the fixed waits of the driver against a clock that counts whole microseconds.
#![allow(
    clippy::expect_used,
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use super::*;

/// Registers that the fixed waits do not touch.
struct NoRegisters;

impl Registers for NoRegisters {
    fn read(&mut self, _offset: u32) -> u32 {
        0
    }
    fn write(&mut self, _offset: u32, _value: u32) {}
}

/// A clock whose real time advances by 1/10 µs at each read, and which gives the time in whole
/// microseconds. The first read can come just before a tick.
struct CoarseClock {
    tenths: u64,
}

impl Clock for CoarseClock {
    fn now_us(&mut self) -> u64 {
        self.tenths += 1;
        self.tenths / 10
    }
}

fn adc_at(tenths: u64) -> Adc<NoRegisters, CoarseClock> {
    let config = Config {
        vrefint_cal: 1654,
        first_channel: 5,
        second_channel: 6,
    };
    Adc::new(NoRegisters, CoarseClock { tenths }, config).expect("a valid configuration")
}

/// Each fixed wait lasts at least its time, at each phase of a clock that counts whole
/// microseconds.
///
/// @relation(SPH-DRV-STM32L4-062, SPH-DRV-STM32L4-063, SPH-DRV-STM32L4-068, scope=function, role=Verifies)
#[test]
fn each_fixed_wait_lasts_at_least_its_time_at_each_clock_phase() {
    for us in [REGULATOR_STARTUP_US, POST_CALIBRATION_US, VREFINT_BUFFER_US] {
        for phase in 0..10 {
            let mut adc = adc_at(phase);
            let start = adc.clock.tenths;
            adc.delay_us(us);
            let waited_tenths = adc.clock.tenths - start;
            assert!(
                waited_tenths >= us * 10,
                "{us} µs from phase {phase}: {waited_tenths} tenths"
            );
        }
    }
}
