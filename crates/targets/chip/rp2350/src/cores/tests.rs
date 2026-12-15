// @relation(SPH-CHIP-RP2350-014, SPH-CHIP-RP2350-015, SPH-CHIP-RP2350-016, SPH-MC-014, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::expect_used,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]
use super::*;
use crate::peripherals::task_peripheral;

/// @relation(SPH-CHIP-RP2350-014, scope=function, role=Verifies)
#[test]
fn the_launch_sequence_is_that_of_the_boot_rom() {
    assert_eq!(
        launch_words(0x1008_0000, 0x2007_0000, 0x1008_0101),
        [0, 0, 1, 0x1008_0000, 0x2007_0000, 0x1008_0101]
    );
}

/// @relation(SPH-CHIP-RP2350-014, scope=function, role=Verifies)
#[test]
fn a_wrong_echo_starts_the_sequence_again_and_the_steps_are_bounded() {
    assert_eq!(next_launch_step(3, 0x1008_0000, 0x1008_0000), 4);
    assert_eq!(next_launch_step(3, 0x1008_0000, 0), 0);
    // A core that always echoes wrongly never completes within the bound.
    let mut step = 0;
    for _ in 0..LAUNCH_STEPS {
        step = next_launch_step(step, 1, 2);
    }
    assert_eq!(step, 0);
    // A core that echoes each word completes in six steps, well within the bound.
    let words = launch_words(1, 2, 3);
    let mut step = 0;
    for _ in 0..words.len() {
        step = next_launch_step(step, words[step], words[step]);
    }
    assert_eq!(step, words.len());
    assert!(usize::try_from(LAUNCH_STEPS).expect("a small bound") >= 2 * words.len());
}

/// @relation(SPH-CHIP-RP2350-016, SPH-MC-014, scope=function, role=Verifies)
#[test]
fn the_count_of_timer1_agrees_within_the_stated_bound() {
    assert!(offsets_agree(1000, 1000, 1001));
    assert!(offsets_agree(1000, 998, 1001), "two ticks behind");
    assert!(
        offsets_agree(1000, 1003, 1001),
        "two ticks ahead of the later read"
    );
    assert!(!offsets_agree(1000, 997, 1001), "three ticks behind");
    assert!(!offsets_agree(1000, 1004, 1001), "three ticks ahead");
    assert!(!offsets_agree(1001, 1000, 1000), "TIMER0 went back");
    assert_eq!(TIME_OFFSET_US, 2);
}

/// @relation(SPH-CHIP-RP2350-015, SPH-CHIP-RP2350-016, scope=function, role=Verifies)
#[test]
fn the_doorbell_is_interrupt_28_and_the_alarm_of_core_1_is_timer1_irq_0() {
    assert_eq!(DOORBELL_IRQ, 28, "SIO_IRQ_BELL_NS");
    assert_eq!(CORE1_ALARM_IRQ, 4, "TIMER1_IRQ_0");
}

/// @relation(SPH-CHIP-RP2350-015, scope=function, role=Verifies)
#[test]
fn a_doorbell_window_is_a_task_peripheral_with_no_reset_and_no_pin() {
    for name in ["bell_to_core1", "bell_to_core0"] {
        let bell = task_peripheral(name).expect("a doorbell");
        assert_eq!(bell.reset, 0, "{name}");
        assert!(bell.pins.is_empty(), "{name}");
        assert_eq!(bell.window, None, "{name}");
    }
}

/// @relation(SPH-CHIP-RP2350-015, SPH-PORT-066, scope=function, role=Verifies)
#[test]
fn each_doorbell_bit_is_a_source_of_line_28_from_64() {
    assert_eq!(doorbell_source(64), Some((28, 0)));
    assert_eq!(doorbell_source(71), Some((28, 7)));
    assert_eq!(doorbell_source(72), None);
    assert_eq!(doorbell_source(28), None, "the line is no source");
    assert_eq!(doorbell_source(63), None);
}
