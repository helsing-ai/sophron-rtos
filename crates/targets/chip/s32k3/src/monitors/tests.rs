// @relation(SPH-CHIP-S32K3-045, SPH-CHIP-S32K3-046, SPH-CHIP-S32K3-047, SPH-CHIP-S32K3-048, SPH-PORT-113, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the clock monitors: their registers, their thresholds for each crystal that the chip
//! layer serves, and the start-up test against a model of a monitor with each fault that the test
//! must find.
#![allow(
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::float_arithmetic,
    clippy::expect_used,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use super::*;
use crate::oscillator::oscillator;
use std::collections::BTreeMap;

/// The registers and the fields of chapter 56, the clock gate of Table 263 and the interrupt of the
/// interrupt map.
/// @relation(SPH-CHIP-S32K3-045, scope=function, role=Verifies)
#[test]
fn the_monitor_registers_are_those_of_the_reference_manual() {
    assert_eq!(
        (CMU_0, CMU_3, CMU_4),
        (0x402B_C000, 0x402B_C060, 0x402B_C080)
    );
    assert_eq!(
        (CMU_GCR, CMU_RCCR, CMU_HTCR, CMU_LTCR, CMU_SR, CMU_IER),
        (0x00, 0x04, 0x08, 0x0C, 0x10, 0x14)
    );
    assert_eq!((GCR_FCE, SR_FLL, SR_FHH, SR_RS), (1, 1, 2, 1 << 4));
    assert_eq!(IER_SYNCHRONOUS, 0b11, "FLLIE and FHHIE only");
    assert_eq!((HFREF_MAX, LFREF_MIN), (0x00FF_FFFC, 3));
    assert_eq!(REQ_CMU, (1, 47));
    assert_eq!(CMU_0_IRQ, 84);
}

/// Each crystal that the chip layer serves: the frequencies from 8 MHz to 40 MHz that divide the
/// VCO frequency.
fn served_crystals() -> Vec<u32> {
    (8..=40)
        .flat_map(|mhz| (0..10).map(move |tenth| mhz * 1_000_000 + tenth * 100_000))
        .filter(|hz| oscillator(*hz, "crystal").is_some())
        .collect()
}

/// The count of a clock of `hz` in the window of `reference_count` cycles of a reference of
/// `reference_hz`.
fn count(hz: f64, reference_count: u32, reference_hz: f64) -> f64 {
    hz * f64::from(reference_count) / reference_hz
}

/// A monitored clock and its reference: the frequency and the variation of each.
#[derive(Clone, Copy, Debug)]
struct Pair {
    hz: u32,
    variation_ppm: u32,
    reference_hz: u32,
    reference_variation_ppm: u32,
}

/// Checks that `t` holds each count of a clock within its variation against a reference within its
/// variation, with the three counts of the module, and refuses a clock 1 % beyond both variations.
fn assert_thresholds_hold(t: Thresholds, pair: Pair) {
    assert_eq!(t.reference_count, pair.reference_hz / WINDOWS_PER_SECOND);
    let (hz, reference_hz) = (f64::from(pair.hz), f64::from(pair.reference_hz));
    let v = f64::from(pair.variation_ppm) / 1e6;
    let rv = f64::from(pair.reference_variation_ppm) / 1e6;
    let window = t.reference_count;
    let slowest = count(hz * (1.0 - v), window, reference_hz * (1.0 + rv));
    let fastest = count(hz * (1.0 + v), window, reference_hz * (1.0 - rv));
    assert!(slowest > 100.0, "{pair:?}: a count of {slowest}");
    assert!(f64::from(t.low) <= slowest - 3.0, "{pair:?}: {t:?}");
    assert!(f64::from(t.high) >= fastest + 3.0, "{pair:?}: {t:?}");
    let beyond = 0.01 + v + rv;
    let too_fast = count(hz * (1.0 + beyond), window, reference_hz);
    let too_slow = count(hz * (1.0 - beyond), window, reference_hz);
    assert!(f64::from(t.high) < too_fast, "{pair:?}: {t:?}");
    assert!(f64::from(t.low) > too_slow, "{pair:?}: {t:?}");
    assert!(t.high <= HFREF_MAX && t.low >= LFREF_MIN);
}

/// For each served crystal, each monitor has a window of 100 µs, a count well above the module
/// deviation, and thresholds that hold each clock within its variation and refuse a clock 1 % beyond
/// it (section 56.5.2, SPH-CHIP-S32K3-047). CMU_0 alone raises the synchronous interrupts, and no
/// monitor an asynchronous event (SPH-CHIP-S32K3-045).
/// @relation(SPH-CHIP-S32K3-045, SPH-CHIP-S32K3-047, scope=function, role=Verifies)
#[test]
fn the_thresholds_hold_each_clock_within_its_variation() {
    let crystals = served_crystals();
    assert!(crystals.contains(&16_000_000), "the FRDM-A-S32K358");
    for crystal in crystals {
        let monitors = clock_monitors(crystal).expect("a served crystal has monitors");
        let pairs = [
            Pair {
                hz: crystal,
                variation_ppm: CRYSTAL_VARIATION_PPM,
                reference_hz: FIRC.hz,
                reference_variation_ppm: FIRC.variation_ppm,
            },
            Pair {
                hz: PROCESSOR_HZ,
                variation_ppm: PLL_VARIATION_PPM,
                reference_hz: crystal,
                reference_variation_ppm: 0,
            },
            Pair {
                hz: AIPS_PLAT_HZ,
                variation_ppm: CRYSTAL_VARIATION_PPM + PLL_VARIATION_PPM,
                reference_hz: FIRC.hz,
                reference_variation_ppm: FIRC.variation_ppm,
            },
        ];
        for (monitor, pair) in monitors.iter().zip(pairs) {
            assert_thresholds_hold(monitor.thresholds, pair);
        }
        assert_eq!(
            monitors.map(|monitor| (monitor.base, monitor.interrupts)),
            [(CMU_0, IER_SYNCHRONOUS), (CMU_3, 0), (CMU_4, 0)]
        );
    }
}

/// Each window is longer than the minimum of section 56.5.1 for a bus clock of 12 MHz or more: three
/// bus clocks and eight plus five monitored clocks, in reference clocks.
/// @relation(SPH-CHIP-S32K3-047, scope=function, role=Verifies)
#[test]
fn each_window_is_longer_than_the_minimum_of_the_reference_manual() {
    for crystal in served_crystals() {
        let monitors = clock_monitors(crystal).expect("a served crystal has monitors");
        let pairs = [
            (crystal, FIRC.hz),
            (PROCESSOR_HZ, crystal),
            (AIPS_PLAT_HZ, FIRC.hz),
        ];
        for (monitor, (hz, reference_hz)) in monitors.iter().zip(pairs) {
            let bus = 3.0 * f64::from(reference_hz) / 12e6;
            let monitored = 8.0 + 5.0 * f64::from(reference_hz) / f64::from(hz);
            let minimum = bus.max(monitored).ceil();
            assert!(f64::from(monitor.thresholds.reference_count) >= minimum);
        }
    }
}

/// A crystal that the chip layer does not serve has no monitors.
/// @relation(SPH-CHIP-S32K3-047, scope=function, role=Verifies)
#[test]
fn a_crystal_with_no_window_has_no_monitors() {
    assert_eq!(clock_monitors(0), None);
    assert_eq!(
        clock_monitors(9_999),
        None,
        "a window of no reference cycle"
    );
}

/// The faults of a monitor that the model can hold.
#[derive(Clone, Copy, Debug, Default)]
struct Faults {
    /// The monitor counts no cycle of its clock.
    stuck_counter: bool,
    /// The comparator never sets FHH.
    no_high: bool,
    /// The comparator never sets FLL.
    no_low: bool,
    /// The monitor does not stop.
    no_stop: bool,
}

/// A model of the monitors, with a healthy clock at its nominal count.
struct Model {
    faults: Faults,
    count: BTreeMap<usize, u32>,
    running: BTreeMap<usize, (u32, u32, u32)>,
    events: BTreeMap<usize, u32>,
    log: Vec<(usize, u32, u32, u32, u32)>,
}

impl Model {
    fn new(faults: Faults, monitors: &[Monitor]) -> Model {
        let count = monitors
            .iter()
            .map(|monitor| {
                let t = monitor.thresholds;
                (monitor.base, (t.high + t.low) / 2)
            })
            .collect();
        Model {
            faults,
            count,
            running: BTreeMap::new(),
            events: BTreeMap::new(),
            log: Vec::new(),
        }
    }
}

impl MonitorSteps for Model {
    fn start(&mut self, base: usize, thresholds: Thresholds, interrupts: u32) {
        let count = if self.faults.stuck_counter {
            0
        } else {
            self.count[&base]
        };
        let mut events = 0;
        if count > thresholds.high && !self.faults.no_high {
            events |= SR_FHH;
        }
        if count < thresholds.low && !self.faults.no_low {
            events |= SR_FLL;
        }
        self.events.insert(base, events);
        self.running.insert(
            base,
            (thresholds.reference_count, thresholds.high, thresholds.low),
        );
        self.log.push((
            base,
            thresholds.reference_count,
            thresholds.high,
            thresholds.low,
            interrupts,
        ));
    }
    fn events_arrived(&mut self, base: usize, events: u32) -> bool {
        self.events.get(&base).copied().unwrap_or(0) & events == events
    }
    fn stop(&mut self, base: usize) -> bool {
        if self.faults.no_stop {
            return false;
        }
        self.running.remove(&base);
        self.events.remove(&base);
        true
    }
    fn events(&mut self, base: usize) -> u32 {
        self.events.get(&base).copied().unwrap_or(0)
    }
}

/// A working monitor passes: the test runs it with a high threshold below its count, then with a low
/// threshold above it, with no interrupt, and then starts it with its thresholds and its interrupts,
/// with no event (SPH-CHIP-S32K3-048, SPH-CHIP-S32K3-045).
/// @relation(SPH-CHIP-S32K3-048, SPH-CHIP-S32K3-045, SPH-PORT-113, scope=function, role=Verifies)
#[test]
fn a_working_monitor_passes_and_starts_with_its_thresholds() {
    let monitors = clock_monitors(16_000_000).expect("the FRDM-A-S32K358 crystal");
    let mut model = Model::new(Faults::default(), &monitors);
    assert!(test_and_start_monitors(&mut model, &monitors));
    for monitor in &monitors {
        let t = monitor.thresholds;
        let runs: Vec<_> = model
            .log
            .iter()
            .filter(|run| run.0 == monitor.base)
            .copied()
            .collect();
        assert_eq!(
            runs,
            [
                (monitor.base, t.reference_count, t.low / 2, LFREF_MIN, 0),
                (monitor.base, t.reference_count, HFREF_MAX, t.high * 2, 0),
                (
                    monitor.base,
                    t.reference_count,
                    t.high,
                    t.low,
                    monitor.interrupts
                ),
            ]
        );
        assert_eq!(model.events(monitor.base), 0, "no event after the start");
        assert!(model.running.contains_key(&monitor.base));
    }
}

/// A monitor that counts nothing, that sets no FHH, that sets no FLL, or that does not stop fails
/// the test, and the test starts no later monitor (SPH-CHIP-S32K3-048).
/// @relation(SPH-CHIP-S32K3-048, SPH-PORT-113, scope=function, role=Verifies)
#[test]
fn each_fault_of_a_monitor_fails_its_test() {
    let monitors = clock_monitors(16_000_000).expect("the FRDM-A-S32K358 crystal");
    for fault in [
        Faults {
            stuck_counter: true,
            ..Faults::default()
        },
        Faults {
            no_high: true,
            ..Faults::default()
        },
        Faults {
            no_low: true,
            ..Faults::default()
        },
        Faults {
            no_stop: true,
            ..Faults::default()
        },
    ] {
        let mut model = Model::new(fault, &monitors);
        assert!(!test_and_start_monitors(&mut model, &monitors), "{fault:?}");
        assert!(
            model.log.iter().all(|run| run.0 == CMU_0),
            "{fault:?}: only the first monitor ran"
        );
    }
}

/// The self-test step fails on an event of any monitor, and passes with none (SPH-CHIP-S32K3-046).
/// @relation(SPH-CHIP-S32K3-046, scope=function, role=Verifies)
#[test]
fn the_self_test_step_fails_on_an_event_of_any_monitor() {
    let monitors = clock_monitors(16_000_000).expect("the FRDM-A-S32K358 crystal");
    let mut model = Model::new(Faults::default(), &monitors);
    assert!(test_and_start_monitors(&mut model, &monitors));
    assert!(clocks_hold(&mut model, &monitors));
    for monitor in &monitors {
        for event in [SR_FHH, SR_FLL] {
            let mut model = Model::new(Faults::default(), &monitors);
            assert!(test_and_start_monitors(&mut model, &monitors));
            model.events.insert(monitor.base, event);
            assert!(
                !clocks_hold(&mut model, &monitors),
                "{:#x} {event}",
                monitor.base
            );
        }
    }
}
