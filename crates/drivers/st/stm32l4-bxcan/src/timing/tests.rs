// @relation(SPH-DRV-STM32L4-002, SPH-DRV-STM32L4-003, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the bit timing.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::integer_division,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]
use super::*;

/// The kernel clock of CAN1: PCLK1 with SYSCLK at 80 MHz and APB1 not divided.
const PCLK1_80_MHZ: u32 = 80_000_000;
const ONE_MBIT: u32 = 1_000_000;

fn timing(prescaler: u32, segment1: u32, segment2: u32, jump_width: u32) -> BitTiming {
    BitTiming {
        prescaler,
        segment1,
        segment2,
        jump_width,
    }
}

/// The timing at 80 MHz and 1 Mbit/s. At 80 MHz and 1 Mbit/s a bit is 80 kernel clocks, so a bit of
/// 8 to 25 time quanta has 8, 10, 16 or 20. With 20 time quanta (prescaler 4) the sample point of
/// 87.5 % is 17.5 time quanta, which no BS1 gives: BS1 = 16 gives 85 %, and BS1 = 17 does not fit
/// TS1. With 16 time quanta (prescaler 5) BS1 = 13 and BS2 = 2 give 87.5 % exactly, which is
/// nearer, so it wins. CAN_BTR: BRP = 4, TS1 = 12, TS2 = 1, SJW = 0. A time quantum is 62.5 ns, and
/// the jump width is one time quantum.
///
/// @relation(SPH-DRV-STM32L4-001, SPH-DRV-STM32L4-002, scope=function, role=Verifies)
#[test]
fn one_mbit_at_80_mhz_has_16_quanta_and_the_sample_point_at_87_5_percent() {
    let computed = BitTiming::compute(PCLK1_80_MHZ, ONE_MBIT, 875).expect("80 MHz gives 1 Mbit/s");
    assert_eq!(computed, timing(5, 13, 2, 1));
    assert_eq!(computed.quanta(), 16);
    assert_eq!(computed.bit_clocks(), 80);
    assert_eq!(computed.sample_permille(), 875);
    // BRP = 4 in bits 9:0, TS1 = 12 in bits 19:16, TS2 = 1 in bits 22:20, SJW = 0 in bits 25:24.
    assert_eq!(computed.btr(), Some(0x001C_0004));
}

/// A request of 85 % at 80 MHz finds the exact sample point with 20 time quanta: BRP = 3, TS1 = 15,
/// TS2 = 2, SJW = 1.
///
/// @relation(SPH-DRV-STM32L4-002, scope=function, role=Verifies)
#[test]
fn a_request_of_85_percent_at_80_mhz_has_20_quanta() {
    let computed = BitTiming::compute(PCLK1_80_MHZ, ONE_MBIT, 850).expect("80 MHz gives 1 Mbit/s");
    assert_eq!(computed, timing(4, 16, 3, 2));
    assert_eq!(computed.sample_permille(), 850);
    assert_eq!(computed.btr(), Some(0x012F_0003));
}

/// @relation(SPH-DRV-STM32L4-002, scope=function, role=Verifies)
#[test]
fn a_request_of_80_percent_at_80_mhz_gives_the_exact_sample_point() {
    let computed = BitTiming::compute(PCLK1_80_MHZ, ONE_MBIT, 800).expect("80 MHz gives 1 Mbit/s");
    assert_eq!(computed, timing(4, 15, 4, 3));
    assert_eq!(computed.sample_permille(), 800);
    assert_eq!(computed.btr(), Some(0x023E_0003));
}

/// At 48 MHz a bit of 1 Mbit/s is 48 kernel clocks: 24 time quanta with prescaler 2. BS1 cannot
/// be longer than 16 time quanta, so the latest sample point of 24 time quanta is 17 / 24, 70.8 %,
/// outside the window. The search then takes 16 time quanta with prescaler 3: BS1 = 13 and BS2 = 2
/// give 87.5 % exactly.
///
/// @relation(SPH-DRV-STM32L4-002, scope=function, role=Verifies)
#[test]
fn one_mbit_at_48_mhz_takes_16_quanta_because_ts1_cannot_hold_the_longer_bit() {
    let computed = BitTiming::compute(48_000_000, ONE_MBIT, 875).expect("48 MHz gives 1 Mbit/s");
    assert_eq!(computed, timing(3, 13, 2, 1));
    assert_eq!(computed.sample_permille(), 875);
    assert_eq!(computed.btr(), Some(0x001C_0002));
}

/// At 16 MHz (the HSI16) a bit of 1 Mbit/s is 16 kernel clocks: 16 time quanta with prescaler 1.
///
/// @relation(SPH-DRV-STM32L4-002, scope=function, role=Verifies)
#[test]
fn one_mbit_at_16_mhz_has_16_quanta_with_no_prescaler() {
    let computed = BitTiming::compute(16_000_000, ONE_MBIT, 875).expect("16 MHz gives 1 Mbit/s");
    assert_eq!(computed, timing(1, 13, 2, 1));
    assert_eq!(computed.btr(), Some(0x001C_0000));
}

/// At 80 MHz and 500 kbit/s a bit is 160 kernel clocks: 20 time quanta with BRP = 7. The jump
/// width stays at most 4 time quanta.
///
/// @relation(SPH-DRV-STM32L4-002, scope=function, role=Verifies)
#[test]
fn half_a_megabit_at_80_mhz_keeps_the_jump_width_at_most_four() {
    let computed = BitTiming::compute(PCLK1_80_MHZ, 500_000, 750).expect("80 MHz gives 500 kbit/s");
    assert_eq!(computed, timing(8, 14, 5, 4));
    assert_eq!(computed.sample_permille(), 750);
    assert_eq!(computed.jump_width, 4);
}

/// Each computed timing at the clocks of the chip layer obeys each rule of SPH-DRV-STM32L4-002.
///
/// @relation(SPH-DRV-STM32L4-002, scope=function, role=Verifies)
#[test]
fn each_computed_timing_obeys_each_rule() {
    let clocks = [
        8_000_000, 16_000_000, 24_000_000, 48_000_000, 64_000_000, 80_000_000,
    ];
    let rates = [125_000, 250_000, 500_000, 1_000_000];
    let samples = [750, 800, 850, 875];
    let mut computed_count = 0;
    for clock in clocks {
        for (rate, sample) in rates
            .iter()
            .flat_map(|rate| samples.map(|sample| (*rate, sample)))
        {
            if let Some(computed) = BitTiming::compute(clock, rate, sample) {
                assert_obeys_each_rule(computed, clock, rate);
                computed_count += 1;
            }
        }
    }
    assert!(computed_count > 0);
}

fn assert_obeys_each_rule(computed: BitTiming, clock: u32, rate: u32) {
    assert_eq!(clock / computed.bit_clocks(), rate, "{computed:?}");
    assert_eq!(clock % computed.bit_clocks(), 0, "{computed:?}");
    assert!((8..=25).contains(&computed.quanta()), "{computed:?}");
    assert!((2..=8).contains(&computed.segment2), "{computed:?}");
    let jump = (computed.segment2 - 1).min(4);
    assert_eq!(computed.jump_width, jump, "{computed:?}");
    let point = computed.sample_permille();
    assert!((750..=875).contains(&point), "{computed:?}");
    assert!(computed.btr().is_some(), "{computed:?}");
}

/// A clock that no prescaler divides into the bit rate with 8 to 25 time quanta gives no timing.
///
/// @relation(SPH-DRV-STM32L4-002, scope=function, role=Verifies)
#[test]
fn a_clock_with_no_exact_division_gives_no_timing() {
    assert_eq!(BitTiming::compute(80_000_001, ONE_MBIT, 875), None);
    assert_eq!(BitTiming::compute(7_000_000, ONE_MBIT, 875), None);
    assert_eq!(BitTiming::compute(PCLK1_80_MHZ, 0, 875), None);
    assert_eq!(BitTiming::compute(0, ONE_MBIT, 875), None);
    assert_eq!(BitTiming::compute(PCLK1_80_MHZ, PCLK1_80_MHZ, 875), None);
}

/// A bit rate below 125 kbit/s gives no timing, because the bound of each wait covers the longest
/// frame at 125 kbit/s; 125 kbit/s itself gives a timing.
///
/// @relation(SPH-DRV-STM32L4-002, scope=function, role=Verifies)
#[test]
fn a_bit_rate_below_125_kbit_gives_no_timing() {
    assert_eq!(BitTiming::compute(PCLK1_80_MHZ, 100_000, 875), None);
    assert_eq!(BitTiming::compute(PCLK1_80_MHZ, 20_000, 875), None);
    assert_eq!(
        BitTiming::compute(PCLK1_80_MHZ, MIN_BIT_RATE - 1, 875),
        None
    );
    assert!(BitTiming::compute(PCLK1_80_MHZ, MIN_BIT_RATE, 875).is_some());
}

/// A requested sample point outside 75 % to 87.5 % gives no timing.
///
/// @relation(SPH-DRV-STM32L4-002, SPH-DRV-STM32L4-003, scope=function, role=Verifies)
#[test]
fn a_requested_sample_point_outside_the_window_gives_no_timing() {
    assert_eq!(BitTiming::compute(PCLK1_80_MHZ, ONE_MBIT, 749), None);
    assert_eq!(BitTiming::compute(PCLK1_80_MHZ, ONE_MBIT, 876), None);
    assert!(BitTiming::compute(PCLK1_80_MHZ, ONE_MBIT, 750).is_some());
}

/// CAN_BTR refuses each length that its field cannot hold, a jump width that is not smaller than
/// BS2, and a sample point outside 75 % to 87.5 %.
///
/// @relation(SPH-DRV-STM32L4-003, scope=function, role=Verifies)
#[test]
fn btr_refuses_each_timing_that_the_register_or_the_window_cannot_hold() {
    let good = timing(4, 16, 3, 2);
    assert!(good.btr().is_some());
    let refused = [
        BitTiming {
            prescaler: 0,
            ..good
        },
        BitTiming {
            prescaler: 1025,
            ..good
        },
        BitTiming {
            segment1: 0,
            ..good
        },
        BitTiming {
            segment1: 17,
            ..good
        },
        BitTiming {
            segment2: 0,
            ..good
        },
        BitTiming {
            segment2: 9,
            ..good
        },
        BitTiming {
            jump_width: 0,
            ..good
        },
        BitTiming {
            jump_width: 3,
            ..good
        },
        BitTiming {
            jump_width: 5,
            segment2: 8,
            segment1: 16,
            ..good
        },
        // 13 / 20 = 65 %.
        timing(4, 12, 7, 2),
        // 15 / 16 = 93.75 %.
        timing(5, 14, 1, 1),
        // The jump width equals BS2.
        timing(5, 12, 3, 3),
    ];
    for candidate in refused {
        assert_eq!(candidate.btr(), None, "{candidate:?}");
    }
    assert_eq!(
        BitTiming {
            prescaler: 1024,
            ..good
        }
        .btr(),
        Some(0x012F_03FF)
    );
}

/// A tie in the distance to the requested sample point goes to the timing with more time quanta.
/// At 80 MHz and 500 kbit/s, 80 % is exact with 20 time quanta (BS1 = 15) and with 10 time quanta
/// (BS1 = 7); the timing with 20 wins.
///
/// @relation(SPH-DRV-STM32L4-002, scope=function, role=Verifies)
#[test]
fn a_tie_goes_to_more_quanta() {
    let computed = BitTiming::compute(PCLK1_80_MHZ, 500_000, 800).expect("a timing");
    assert_eq!(computed, timing(8, 15, 4, 3));
    assert_eq!(computed.sample_permille(), 800);
}

/// A tie with the same time quanta goes to the longer BS2. At 20 MHz and 1 Mbit/s a bit has 20 or
/// 10 time quanta. A request of 82.5 % is as far from 80 % (BS2 = 4) as from 85 % (BS2 = 3) with
/// 20 time quanta, and as far from 80 % with 10; BS2 = 4 of 20 time quanta wins.
///
/// @relation(SPH-DRV-STM32L4-002, scope=function, role=Verifies)
#[test]
fn a_tie_with_the_same_quanta_goes_to_the_longer_segment_2() {
    let computed = BitTiming::compute(20_000_000, ONE_MBIT, 825).expect("20 MHz gives 1 Mbit/s");
    assert_eq!(computed, timing(1, 15, 4, 3));
    assert_eq!(computed.sample_permille(), 800);
}

/// At 8 MHz and 1 Mbit/s a bit has 8 time quanta, and only BS2 = 2 (75 %) gives a sample point
/// inside the window, so a request of 87.5 % gives it.
///
/// @relation(SPH-DRV-STM32L4-002, scope=function, role=Verifies)
#[test]
fn the_nearest_sample_point_inside_the_window_wins_when_the_request_cannot_be_met() {
    let computed = BitTiming::compute(8_000_000, ONE_MBIT, 875).expect("8 MHz gives 1 Mbit/s");
    assert_eq!(computed, timing(1, 5, 2, 1));
    assert_eq!(computed.sample_permille(), 750);
}
