// @relation(SPH-DRV-STM32H7-036, SPH-DRV-STM32H7-037, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the bit timing of the FDCAN driver: the computation from the kernel clock, and the
//! refusal of a rate or a timing that the registers cannot hold.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::excessive_nesting,
    clippy::cognitive_complexity,
    missing_docs,
    reason = "test code; the model of the FDCAN block follows the flow charts of RM0433"
)]

mod model;

use hs_sophron_stm32h7_fdcan::{
    BitTiming, Config, DATA_QUANTA, Error, Fdcan, Filter, Instance, MAX_FILTERS, Mode,
    NOMINAL_QUANTA, RamRange,
};
use model::Model;

/// Gives the bit rate and the sample point in thousandths of a timing at `kernel_hz`.
fn rate_and_sample(timing: BitTiming, kernel_hz: u32) -> (u32, u32) {
    let quanta = 1 + timing.segment1 + timing.segment2;
    let rate = kernel_hz / (timing.prescaler * quanta);
    let sample = (1 + timing.segment1) * 1000 / quanta;
    (rate, sample)
}

/// @relation(SPH-DRV-STM32H7-036, scope=function, role=Verifies)
#[test]
fn each_common_rate_is_exact_from_8_and_24_mhz() {
    for kernel_hz in [8_000_000, 24_000_000] {
        for rate in [125_000, 250_000, 500_000, 1_000_000] {
            let timing = BitTiming::nominal(kernel_hz, rate, 875).expect("exact");
            let (got, sample) = rate_and_sample(timing, kernel_hz);
            assert_eq!(got, rate, "{kernel_hz} Hz, {rate} bit/s");
            assert_eq!(timing.bit_clocks() * rate, kernel_hz, "no remainder");
            // Phase segment 2 has at least 2 tq, so a bit of 8 tq has its sample point at 750.
            let quanta = 1 + timing.segment1 + timing.segment2;
            let nearest = sample.abs_diff(875) <= 1000 / quanta || timing.segment2 == 2;
            assert!(nearest, "sample point {sample} with {quanta} tq");
            assert!(timing.jump_width < timing.segment2);
            assert!(timing.nbtp().is_some());
        }
    }
}

/// @relation(SPH-DRV-STM32H7-036, scope=function, role=Verifies)
#[test]
fn one_megabit_from_8_mhz_has_its_sample_point_at_three_quarters() {
    let timing = BitTiming::nominal(8_000_000, 1_000_000, 875).unwrap();
    assert_eq!(
        (timing.prescaler, timing.segment1, timing.segment2),
        (1, 5, 2)
    );
}

/// @relation(SPH-DRV-STM32H7-036, scope=function, role=Verifies)
#[test]
fn one_megabit_from_24_mhz_has_24_quanta_and_the_sample_point_at_seven_eighths() {
    let timing = BitTiming::nominal(24_000_000, 1_000_000, 875).unwrap();
    assert_eq!(
        timing,
        BitTiming {
            prescaler: 1,
            segment1: 20,
            segment2: 3,
            jump_width: 2,
        }
    );
    assert_eq!(timing.nbtp(), Some((1 << 25) | (19 << 8) | 2));
}

/// @relation(SPH-DRV-STM32H7-036, scope=function, role=Verifies)
#[test]
fn the_data_phase_of_2_mhz_from_8_mhz_has_4_quanta() {
    let timing = BitTiming::data(8_000_000, 2_000_000, 750).unwrap();
    assert_eq!(timing.prescaler, 1);
    assert_eq!(1 + timing.segment1 + timing.segment2, 4);
    assert_eq!(timing.segment2, 1);
    assert_eq!(timing.dbtp(), Some(1 << 8));
    assert!(
        BitTiming::nominal(8_000_000, 2_000_000, 750).is_none(),
        "4 tq is not a nominal bit"
    );
}

/// @relation(SPH-DRV-STM32H7-036, scope=function, role=Verifies)
#[test]
fn a_rate_that_no_prescaler_gives_exactly_is_refused() {
    assert!(
        BitTiming::nominal(8_000_000, 300_000, 875).is_none(),
        "26.7 clocks"
    );
    assert!(
        BitTiming::nominal(24_000_000, 5_000_000, 875).is_none(),
        "4.8 clocks"
    );
    assert!(
        BitTiming::nominal(8_000_000, 1_000_000, 875).is_some(),
        "8 tq"
    );
    assert!(
        BitTiming::nominal(7_000_000, 1_000_000, 875).is_none(),
        "7 tq is too few"
    );
    assert!(BitTiming::nominal(8_000_000, 0, 875).is_none(), "no rate");
    assert!(BitTiming::nominal(0, 500_000, 875).is_none(), "no clock");
}

/// @relation(SPH-DRV-STM32H7-036, scope=function, role=Verifies)
#[test]
fn a_sample_point_out_of_its_range_is_refused() {
    assert!(BitTiming::nominal(8_000_000, 500_000, 499).is_none());
    assert!(BitTiming::nominal(8_000_000, 500_000, 901).is_none());
    assert!(BitTiming::nominal(8_000_000, 500_000, 500).is_some());
    assert!(BitTiming::nominal(8_000_000, 500_000, 900).is_some());
}

/// Gives the prescaler and the time quanta of the smallest prescaler from 1 to 512 that divides the
/// kernel clock into the bit rate exactly with `quanta` time quanta, by a search through each
/// prescaler.
fn smallest_prescaler(kernel_hz: u32, bit_rate: u32, quanta: (u32, u32)) -> Option<(u32, u32)> {
    if bit_rate == 0 || !kernel_hz.is_multiple_of(bit_rate) {
        return None;
    }
    let clocks = kernel_hz / bit_rate;
    (1..=512)
        .filter(|prescaler| clocks.is_multiple_of(*prescaler))
        .map(|prescaler| (prescaler, clocks / prescaler))
        .find(|(_, count)| (quanta.0..=quanta.1).contains(count))
}

/// The driver gives the timing of the smallest prescaler of each exact rate, for kernel clocks from
/// 0 to 100 MHz and bit rates from 1 kbit/s to 8 Mbit/s, and refuses each other rate.
/// @relation(SPH-DRV-STM32H7-036, scope=function, role=Verifies)
#[test]
fn the_timing_is_the_smallest_prescaler_of_an_exact_rate() {
    let mut kernel_clocks = vec![0, 1, 7_000_000, 12_345_678, 12_800_000, 12_825_000];
    kernel_clocks.extend((1..=100).map(|mhz| mhz * 1_000_000));
    let mut rates: Vec<u32> = (1_000..=1_000_000).step_by(997).collect();
    rates.extend([
        1_000, 10_000, 125_000, 250_000, 500_000, 1_000_000, 2_000_000, 5_000_000, 8_000_000,
    ]);
    let mut found = 0;
    for &kernel_hz in &kernel_clocks {
        for &rate in &rates {
            let cases = [
                (BitTiming::nominal(kernel_hz, rate, 875), NOMINAL_QUANTA),
                (BitTiming::data(kernel_hz, rate, 750), DATA_QUANTA),
            ];
            for (timing, quanta) in cases {
                let expected = smallest_prescaler(kernel_hz, rate, quanta);
                let got =
                    timing.map(|timing| (timing.prescaler, 1 + timing.segment1 + timing.segment2));
                assert_eq!(got, expected, "{kernel_hz} Hz, {rate} bit/s, {quanta:?} tq");
                found += usize::from(got.is_some());
            }
        }
    }
    assert!(found > 1_000, "the grid holds exact rates: {found}");
    assert_eq!(
        BitTiming::nominal(12_800_000, 1_000, 875).map(|timing| timing.prescaler),
        Some(512),
        "the largest prescaler"
    );
    assert!(
        BitTiming::nominal(12_825_000, 1_000, 875).is_none(),
        "25 tq needs a prescaler of 513"
    );
}

/// @relation(SPH-DRV-STM32H7-036, scope=function, role=Verifies)
#[test]
fn a_slow_rate_takes_a_larger_prescaler() {
    let timing = BitTiming::nominal(24_000_000, 10_000, 875).unwrap();
    assert_eq!(rate_and_sample(timing, 24_000_000).0, 10_000);
    assert!(timing.prescaler > 1);
    assert!(timing.nbtp().is_some());
}

/// @relation(SPH-DRV-STM32H7-037, scope=function, role=Verifies)
#[test]
fn a_field_that_its_register_cannot_hold_is_refused() {
    let good = BitTiming {
        prescaler: 1,
        segment1: 12,
        segment2: 3,
        jump_width: 2,
    };
    assert!(good.nbtp().is_some());
    assert!(good.dbtp().is_some());
    let wide = BitTiming {
        prescaler: 513,
        ..good
    };
    assert!(wide.nbtp().is_none(), "NBRP has 9 bits");
    let long = BitTiming {
        segment1: 33,
        ..good
    };
    assert!(long.nbtp().is_some());
    assert!(long.dbtp().is_none(), "DTSEG1 has 5 bits");
    let zero = BitTiming {
        prescaler: 0,
        ..good
    };
    assert!(zero.nbtp().is_none());
    assert!(zero.dbtp().is_none());
}

/// @relation(SPH-DRV-STM32H7-037, scope=function, role=Verifies)
#[test]
fn a_jump_width_not_below_phase_segment_2_is_refused() {
    let timing = BitTiming {
        prescaler: 1,
        segment1: 12,
        segment2: 3,
        jump_width: 3,
    };
    assert!(timing.nbtp().is_none());
}

fn config(mode: Mode) -> Config {
    Config {
        instance: Instance::Fdcan1,
        mode,
        nominal: BitTiming::nominal(8_000_000, 500_000, 875).unwrap(),
        filters: [Filter {
            extended: false,
            id: 0,
            mask: 0,
        }; MAX_FILTERS],
        filter_count: 1,
        ram: RamRange {
            start: 0,
            words: 256,
        },
        rx_elements: 4,
        tx_elements: 2,
    }
}

/// @relation(SPH-DRV-STM32H7-037, scope=function, role=Verifies)
#[test]
fn a_data_rate_below_the_nominal_rate_is_refused_with_no_register_access() {
    let slow = BitTiming::data(8_000_000, 250_000, 750).unwrap();
    let mut model = Model::new();
    assert_eq!(
        Fdcan::start(&mut model, &config(Mode::FdSwitched(slow))).err(),
        Some(Error::Timing)
    );
    let bad = BitTiming {
        prescaler: 33,
        segment1: 2,
        segment2: 1,
        jump_width: 1,
    };
    assert_eq!(
        Fdcan::start(&mut model, &config(Mode::FdSwitched(bad))).err(),
        Some(Error::Timing)
    );
    let mut nominal = config(Mode::Classic);
    nominal.nominal.jump_width = nominal.nominal.segment2;
    assert_eq!(
        Fdcan::start(&mut model, &nominal).err(),
        Some(Error::Timing)
    );
    assert_eq!(model.writes, []);
}

/// @relation(SPH-DRV-STM32H7-036, scope=function, role=Verifies)
#[test]
fn a_switched_data_phase_writes_dbtp() {
    let data = BitTiming::data(8_000_000, 2_000_000, 750).unwrap();
    let mut model = Model::new();
    Fdcan::start(&mut model, &config(Mode::FdSwitched(data))).unwrap();
    assert_eq!(
        model.controllers[0].registers[&hs_sophron_stm32h7_fdcan::DBTP],
        data.dbtp().unwrap()
    );
}
