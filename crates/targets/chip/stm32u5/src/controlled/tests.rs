// @relation(SPH-CHIP-U5-004, SPH-CHIP-U5-020, SPH-BLD-031, SPH-PORT-059, SPH-PORT-061, SPH-PORT-096, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(clippy::expect_used, reason = "test code panics to report a failure")]
use super::*;

/// Gives each write of a stop as its register address, the bits to clear and the bits to set.
fn writes_of(stop: &Stop) -> Vec<(usize, u32, u32)> {
    stop.writes
        .iter()
        .map(|write| (write.register.address(), write.clear, write.set))
        .collect()
}

/// PH6, the red LED LD6 of the B-U585I-IOT02A, inactive high with the pull-up.
/// @relation(SPH-CHIP-U5-004, SPH-BLD-031, SPH-PORT-059, scope=function, role=Verifies)
#[test]
fn a_controlled_pin_takes_its_port_level_and_pull() {
    let pin = controlled_pin("gpioh", 6, "high", "up");
    assert_eq!(
        pin,
        Some(ControlledPin {
            pin: Pin { port: 7, number: 6 },
            high: true,
            pull: PULL_UP
        })
    );
    let low = controlled_pin("gpioe", 5, "low", "down").map(|pin| (pin.high, pin.pull));
    assert_eq!(low, Some((false, PULL_DOWN)));
    let floating = controlled_pin("gpioa", 0, "low", "none").map(|pin| pin.pull);
    assert_eq!(floating, Some(NO_PULL));
    let last = controlled_pin("gpioi", 15, "low", "none").map(|pin| pin.pin);
    assert_eq!(
        last,
        Some(Pin {
            port: 8,
            number: 15
        }),
        "GPIOI is port 8"
    );
}

/// @relation(SPH-BLD-031, scope=function, role=Verifies)
#[test]
fn an_unknown_port_pin_level_or_pull_is_refused() {
    assert_eq!(controlled_pin("gpioz", 5, "low", "down"), None);
    assert_eq!(
        controlled_pin("gpioj", 5, "low", "down"),
        None,
        "the STM32U575 and STM32U585 have no port J"
    );
    assert_eq!(controlled_pin("gpioe", 16, "low", "down"), None);
    assert_eq!(controlled_pin("gpioe", 5, "off", "down"), None);
    assert_eq!(controlled_pin("gpioe", 5, "low", "sideways"), None);
}

/// TIM1 and FDCAN1 at their Secure aliases, each written only when its clock runs.
/// @relation(SPH-CHIP-U5-020, SPH-BLD-031, SPH-PORT-061, SPH-PORT-096, scope=function, role=Verifies)
#[test]
fn the_safe_state_stops_only_the_peripherals_that_it_knows() {
    let tim1 = safe_state_stop("tim1").expect("tim1");
    assert_eq!(
        (tim1.clock.0.address(), tim1.clock.1),
        (0x5602_0CA4, 1 << 11),
        "RCC_APB2ENR.TIM1EN"
    );
    assert_eq!(
        writes_of(&tim1),
        [(0x5001_2C44, u32::MAX, 0), (0x5001_2C00, u32::MAX, 0)],
        "BDTR and CR1 cleared"
    );
    let fdcan1 = safe_state_stop("fdcan1").expect("fdcan1");
    assert_eq!(
        (fdcan1.clock.0.address(), fdcan1.clock.1),
        (0x5602_0CA0, 1 << 9),
        "RCC_APB1ENR2.FDCAN1EN"
    );
    assert_eq!(
        writes_of(&fdcan1),
        [(0x5000_A418, 0, 1)],
        "FDCAN1_CCCR.INIT set"
    );
    assert_eq!(safe_state_stop("usart1"), None);
}
