// @relation(SPH-CHIP-H7-002, SPH-CHIP-H7-008, SPH-BLD-031, SPH-PORT-059, SPH-PORT-061, SPH-PORT-096, scope=file, role=Verifies)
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

/// @relation(SPH-CHIP-H7-002, SPH-BLD-031, SPH-PORT-059, scope=function, role=Verifies)
#[test]
fn a_controlled_pin_takes_its_port_level_and_pull() {
    let pin = controlled_pin("gpioe", 5, "low", "down");
    assert_eq!(
        pin,
        Some(ControlledPin {
            pin: Pin { port: 4, number: 5 },
            high: false,
            pull: PULL_DOWN
        })
    );
    let high = controlled_pin("gpioj", 9, "high", "up").map(|pin| (pin.high, pin.pull));
    assert_eq!(high, Some((true, PULL_UP)));
    let floating = controlled_pin("gpioa", 0, "low", "none").map(|pin| pin.pull);
    assert_eq!(floating, Some(NO_PULL));
    let last = controlled_pin("gpiok", 15, "low", "none").map(|pin| pin.pin);
    assert_eq!(
        last,
        Some(Pin {
            port: 10,
            number: 15
        }),
        "GPIOK is port 10"
    );
}

/// @relation(SPH-BLD-031, scope=function, role=Verifies)
#[test]
fn an_unknown_port_pin_level_or_pull_is_refused() {
    assert_eq!(controlled_pin("gpioz", 5, "low", "down"), None);
    assert_eq!(
        controlled_pin("gpiol", 5, "low", "down"),
        None,
        "the port after GPIOK"
    );
    assert_eq!(controlled_pin("gpioe", 16, "low", "down"), None);
    assert_eq!(controlled_pin("gpioe", 5, "off", "down"), None);
    assert_eq!(controlled_pin("gpioe", 5, "low", "sideways"), None);
}

/// @relation(SPH-CHIP-H7-008, SPH-BLD-031, SPH-PORT-061, SPH-PORT-096, scope=function, role=Verifies)
#[test]
fn the_safe_state_stops_only_the_peripherals_that_it_knows() {
    let tim1 = safe_state_stop("tim1").expect("tim1");
    assert_eq!(
        (tim1.clock.0.address(), tim1.clock.1),
        (0x5802_44F0, 1),
        "RCC_APB2ENR.TIM1EN"
    );
    assert_eq!(
        writes_of(&tim1),
        [(0x4001_0044, u32::MAX, 0), (0x4001_0000, u32::MAX, 0)],
        "BDTR and CR1 cleared"
    );
    let fdcan1 = safe_state_stop("fdcan1").expect("fdcan1");
    assert_eq!(
        writes_of(&fdcan1),
        [(0x4000_A018, 0, 1)],
        "FDCAN1_CCCR.INIT set"
    );
    let fdcan2 = safe_state_stop("fdcan2").expect("fdcan2");
    assert_eq!(
        writes_of(&fdcan2),
        [(0x4000_A418, 0, 1)],
        "FDCAN2_CCCR.INIT set"
    );
    assert_eq!(fdcan1.clock, fdcan2.clock, "one clock for both controllers");
    assert_eq!(fdcan1.clock.0.address(), 0x5802_44EC, "RCC_APB1HENR");
    assert_eq!(safe_state_stop("usart2"), None);
}
