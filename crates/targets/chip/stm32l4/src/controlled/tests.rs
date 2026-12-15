// @relation(SPH-CHIP-L4-005, SPH-CHIP-L4-030, SPH-PORT-054, SPH-BLD-031, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(clippy::expect_used, reason = "test code panics to report a failure")]
use super::*;
use crate::pins::{GPIOA, GPIOB};

/// A controlled pin that is inactive low gives a BSRR word that resets that pin and nothing else.
/// The reset handler and the safe state write the same word (SPH-CHIP-L4-005, SPH-CHIP-L4-030).
/// @relation(SPH-CHIP-L4-005, SPH-CHIP-L4-030, scope=function, role=Verifies)
#[test]
fn an_inactive_low_pin_is_driven_low() {
    let low = controlled_pin("gpioa", 8, "low", "none").expect("PA8");
    assert_eq!(
        low,
        ControlledPin {
            pin: Pin {
                port: GPIOA,
                number: 8
            },
            high: false,
            pull: NO_PULL,
        }
    );
    assert_eq!(inactive_word(low), 1 << (8 + 16), "BR8");
}

/// A controlled pin that is inactive high gives a BSRR word that sets that pin and nothing else
/// (SPH-CHIP-L4-005).
/// @relation(SPH-CHIP-L4-005, scope=function, role=Verifies)
#[test]
fn an_inactive_high_pin_is_driven_high() {
    let high_pin = controlled_pin("gpiob", 2, "high", "none").expect("PB2");
    assert_eq!(
        high_pin.pin,
        Pin {
            port: GPIOB,
            number: 2
        }
    );
    assert!(high_pin.high);
    assert_eq!(inactive_word(high_pin), 1 << 2, "BS2");
}

/// A pin that the package does not have, a level or a pull that the chip layer does not know, are
/// refused (SPH-BLD-031).
/// @relation(SPH-CHIP-L4-005, scope=function, role=Verifies)
#[test]
fn an_unknown_pin_level_or_pull_is_refused() {
    assert_eq!(controlled_pin("gpioc", 0, "low", "none"), None, "PC0");
    assert_eq!(controlled_pin("gpiod", 0, "low", "none"), None);
    assert_eq!(controlled_pin("gpioa", 8, "off", "none"), None);
    assert_eq!(controlled_pin("gpioa", 8, "low", "weak"), None);
    let pulled = controlled_pin("gpioh", 3, "low", "down").map(|pin| pin.pull);
    assert_eq!(pulled, Some(PULL_DOWN));
    let up = controlled_pin("gpioc", 13, "high", "up").map(|pin| pin.pull);
    assert_eq!(up, Some(PULL_UP));
}

/// The safe state resets CAN1 through RCC when its clock runs: CAN1RST is set, then cleared, so that
/// the bxCAN leaves each transfer at once and holds CANTX recessive (SPH-CHIP-L4-030). No other
/// peripheral is a stop.
/// @relation(SPH-CHIP-L4-030, scope=function, role=Verifies)
#[test]
fn the_safe_state_resets_can1_through_rcc() {
    let stop = safe_state_stop("can1").expect("CAN1");
    assert_eq!(stop.clock.0.address(), 0x4002_1058, "RCC_APB1ENR1");
    assert_eq!(stop.clock.1, 1 << 25, "CAN1EN");
    let writes: Vec<(usize, u32, u32)> = stop
        .writes
        .iter()
        .map(|write| (write.register.address(), write.clear, write.set))
        .collect();
    assert_eq!(
        writes,
        [(0x4002_1038, 0, 1 << 25), (0x4002_1038, 1 << 25, 0)],
        "RCC_APB1RSTR1.CAN1RST set, then cleared"
    );
    assert_eq!(safe_state_stop("usart1"), None);
}
