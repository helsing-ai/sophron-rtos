// @relation(SPH-DRV-STM32H7-005, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the IWDG driver against a model of its registers.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_stm32h7_iwdg::{
    Iwdg, KEY_ACCESS, KEY_RELOAD, KEY_START, KR, PR, RLR, Registers, SR, WINR, setting,
};
use hs_sophron_watchdog::Watchdog;

/// A model of the registers: each write, and a status register that reads busy `busy` times.
#[derive(Default)]
struct Model {
    writes: Vec<(u32, u32)>,
    busy: u32,
}

impl Registers for Model {
    fn read(&mut self, offset: u32) -> u32 {
        assert_eq!(offset, SR, "the driver reads only the status");
        if self.busy == 0 {
            return 0;
        }
        self.busy -= 1;
        0b111
    }

    fn write(&mut self, offset: u32, value: u32) {
        self.writes.push((offset, value));
    }
}

/// @relation(SPH-DRV-STM32H7-005, scope=function, role=Verifies)
#[test]
fn the_setting_is_the_smallest_prescaler_that_holds_the_timeout() {
    // 32 kHz: 0.5 s is 16 000 LSI periods; prescaler 4 (PR 0) gives 4000 counts.
    let half = setting(500_000, 0).expect("0.5 s fits");
    assert_eq!((half.prescaler, half.reload), (0, 3999));
    assert_eq!(half.window, 0xFFF, "no window");
    // 0.1 s earliest: 800 counts after the reload.
    let windowed = setting(500_000, 100_000).expect("fits");
    assert_eq!(windowed.window, 3999 - 800);
    // 1 s needs prescaler 8 (PR 1): 4000 counts.
    let second = setting(1_000_000, 0).expect("fits");
    assert_eq!((second.prescaler, second.reload), (1, 3999));
    // The longest timeout, 32.768 s, needs prescaler 256 (PR 6) and the full reload.
    let longest = setting(32_768_000, 0).expect("fits");
    assert_eq!((longest.prescaler, longest.reload), (6, 4095));
    assert_eq!(setting(32_769_000, 0), None, "longer than the counter");
    assert_eq!(setting(0, 0), None, "no timeout");
    assert_eq!(setting(500_000, 500_000), None, "no service time is left");
}

/// @relation(SPH-DRV-STM32H7-005, scope=function, role=Verifies)
#[test]
fn arm_follows_the_sequence_of_the_reference_manual() {
    let mut iwdg = Iwdg::new(Model {
        busy: 3,
        ..Model::default()
    });
    iwdg.arm(500_000, 100_000);
    let model = iwdg.release();
    assert_eq!(
        model.writes,
        [
            (KR, KEY_START),
            (KR, KEY_ACCESS),
            (PR, 0),
            (RLR, 3999),
            (WINR, 3199),
        ],
        "start, unlock, prescaler, reload, then the window after the status clears"
    );
}

/// @relation(SPH-DRV-STM32H7-005, scope=function, role=Verifies)
#[test]
fn arm_without_a_window_reloads_with_the_key() {
    let mut iwdg = Iwdg::new(Model::default());
    iwdg.arm(500_000, 0);
    let model = iwdg.release();
    assert_eq!(model.writes.last(), Some(&(KR, KEY_RELOAD)));
}

/// @relation(SPH-DRV-STM32H7-005, scope=function, role=Verifies)
#[test]
fn service_reloads_the_counter() {
    let mut iwdg = Iwdg::new(Model::default());
    iwdg.service();
    assert_eq!(iwdg.release().writes, [(KR, KEY_RELOAD)]);
}

/// @relation(SPH-DRV-STM32H7-005, scope=function, role=Verifies)
#[test]
fn a_timeout_that_does_not_fit_starts_the_longest_watchdog() {
    let mut iwdg = Iwdg::new(Model::default());
    iwdg.arm(u32::MAX, 0);
    let model = iwdg.release();
    assert_eq!(model.writes[0], (KR, KEY_START), "the watchdog starts");
    assert!(model.writes.contains(&(PR, 6)));
    assert!(model.writes.contains(&(RLR, 4095)));
}
