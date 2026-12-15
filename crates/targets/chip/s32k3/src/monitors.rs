// @relation(SPH-CHIP-S32K3-045, SPH-CHIP-S32K3-046, SPH-CHIP-S32K3-047, SPH-CHIP-S32K3-048, SPH-PORT-113, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The clock monitors of the S32K358 (S32K3 reference manual, chapter 56 and section 24.8): CMU_0
//! checks FXOSC against FIRC, CMU_3 checks CORE_CLK against FXOSC, and CMU_4 checks AIPS_PLAT_CLK
//! against FIRC (SPH-CHIP-S32K3-045). A monitor counts the cycles of its clock in a window of RCCR
//! cycles of its reference clock, and sets FHH or FLL when the count leaves its thresholds (section
//! 56.3.2). A monitor whose reference clock stops closes no window and reports nothing, so a stop of
//! FIRC is a fault for the external watchdog (SPH-AC-011).
//!
//! CMU_0 raises its interrupt on an event, and the interrupt commands the safe state. The only
//! reaction of CMU_3 and CMU_4 is the asynchronous event, a destructive reset, and the safe state
//! commands no reset (SPH-CHIP-S32K3-010), so they run with no event enabled and a self-test step
//! reads them (SPH-CHIP-S32K3-046). The values and the decisions are here for the host tests; the
//! register access is in the target build.

use crate::gmac::AIPS_PLAT_HZ;
use crate::oscillator::PROCESSOR_HZ;

/// The base of CMU_0, CMU_3 and CMU_4 (section 56.6.1).
pub const CMU_0: usize = 0x402B_C000;
/// CMU_3.
pub const CMU_3: usize = 0x402B_C060;
/// CMU_4.
pub const CMU_4: usize = 0x402B_C080;
/// GCR, RCCR, HTCR, LTCR, SR and IER, as offsets from the base of a monitor (section 56.6.1).
pub const CMU_GCR: usize = 0x00;
/// RCCR: the window, in cycles of the reference clock.
pub const CMU_RCCR: usize = 0x04;
/// HTCR: the high threshold of the count.
pub const CMU_HTCR: usize = 0x08;
/// LTCR: the low threshold of the count.
pub const CMU_LTCR: usize = 0x0C;
/// SR: the events and the run status.
pub const CMU_SR: usize = 0x10;
/// IER: the interrupt enables.
pub const CMU_IER: usize = 0x14;
/// GCR.FCE (bit 0): the frequency check runs (section 56.6.2).
pub const GCR_FCE: u32 = 1;
/// SR.FLL (bit 0): the count was below LFREF; written 1 to clear (section 56.6.6).
pub const SR_FLL: u32 = 1 << 0;
/// SR.FHH (bit 1): the count was above HFREF; written 1 to clear.
pub const SR_FHH: u32 = 1 << 1;
/// SR.RS (bit 4): the check runs. GCR.FCE may go to zero only while it reads 1.
pub const SR_RS: u32 = 1 << 4;
/// Both events of SR.
pub const SR_EVENTS: u32 = SR_FHH | SR_FLL;
/// IER.FLLIE (bit 0) and IER.FHHIE (bit 1): the synchronous interrupts, which only CMU_0 has. FLLAIE
/// (bit 2) and FHHAIE (bit 3), the asynchronous events, which give a destructive reset, stay clear
/// (section 56.6.7).
pub const IER_SYNCHRONOUS: u32 = 0b11;
/// The highest HFREF and the lowest LFREF that a monitor takes (sections 56.6.4 and 56.6.5).
pub const HFREF_MAX: u32 = 0x00FF_FFFC;
/// The lowest LFREF.
pub const LFREF_MIN: u32 = 3;
/// PRTN1_COFB1_CLKEN bit 15: REQ47, the clock of CMU_0 to CMU_6, which is off after reset (section
/// 46.1, Table 263).
pub const REQ_CMU: (u32, u32) = (1, 47);
/// The interrupt of CMU_0 on the S32K358 (interrupt map of the reference manual).
pub const CMU_0_IRQ: u8 = 84;

/// The module deviation of a count: three cycles of the monitored clock (section 56.5.2).
const MODULE_COUNTS: u64 = 3;
/// One million: the variations are in parts per million.
const PPM: u64 = 1_000_000;

/// A clock: its nominal frequency, and the variation of its frequency in parts per million.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonitoredClock {
    /// The nominal frequency in hertz.
    pub hz: u32,
    /// The largest deviation from the nominal frequency, in parts per million.
    pub variation_ppm: u32,
}

/// FIRC: 48 MHz within 5 % over process, voltage and temperature (S32K3 data sheet, Table 42).
pub const FIRC: MonitoredClock = MonitoredClock {
    hz: 48_000_000,
    variation_ppm: 50_000,
};
/// The variation of the crystal of a board. The board declaration states no tolerance, so the chip
/// layer takes 1000 ppm, wider than the tolerance of a quartz crystal. The margin is small against
/// the 5 % of FIRC, so it does not hide a fault of either.
pub const CRYSTAL_VARIATION_PPM: u32 = 1_000;
/// The variation of a clock from the PLL against its reference: the accumulated jitter of 840 ps
/// (S32K3 data sheet, Table 44) is below 10 ppm of a window of 100 µs.
pub const PLL_VARIATION_PPM: u32 = 10;
/// The windows in one second: each window is 100 µs of the reference clock.
pub const WINDOWS_PER_SECOND: u32 = 10_000;

/// The settings of one monitor: RCCR.REF_CNT, HTCR.HFREF and LTCR.LFREF.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Thresholds {
    /// The window, in cycles of the reference clock.
    pub reference_count: u32,
    /// The highest count of a healthy clock.
    pub high: u32,
    /// The lowest count of a healthy clock.
    pub low: u32,
}

/// One monitor: its base, its thresholds and the interrupts that it raises on an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Monitor {
    /// The base of the monitor.
    pub base: usize,
    /// Its window and thresholds.
    pub thresholds: Thresholds,
    /// The value of IER: [`IER_SYNCHRONOUS`] for CMU_0, zero for the others.
    pub interrupts: u32,
}

/// Gives a `u64` that holds `value`.
const fn widen(value: u32) -> u64 {
    let [a, b, c, d] = value.to_le_bytes();
    u64::from_le_bytes([a, b, c, d, 0, 0, 0, 0])
}

/// Gives the `u32` that holds `value`, or `None` when `value` does not fit.
const fn narrow(value: u64) -> Option<u32> {
    let [a, b, c, d, e, f, g, h] = value.to_le_bytes();
    if e != 0 || f != 0 || g != 0 || h != 0 {
        return None;
    }
    Some(u32::from_le_bytes([a, b, c, d]))
}

/// Gives `numerator / denominator`, rounded up, or `None` for a zero denominator.
const fn divide_up(numerator: u64, denominator: u64) -> Option<u64> {
    let Some(quotient) = numerator.checked_div(denominator) else {
        return None;
    };
    let Some(rest) = numerator.checked_rem(denominator) else {
        return None;
    };
    if rest == 0 {
        Some(quotient)
    } else {
        quotient.checked_add(1)
    }
}

/// Gives the count of a clock in a window of `window` cycles of a reference clock, rounded up when
/// `up` is true and down when it is false. Each clock is its frequency and a scale in parts per
/// million: one million plus or minus its variation. Gives `None` when a product does not fit.
const fn scaled_count(
    (hz, scale_ppm): (u32, u64),
    (reference_hz, reference_scale_ppm): (u32, u64),
    window: u32,
    up: bool,
) -> Option<u64> {
    let (Some(numerator), Some(denominator)) = (
        widen(hz).checked_mul(scale_ppm),
        widen(reference_hz).checked_mul(reference_scale_ppm),
    ) else {
        return None;
    };
    let Some(numerator) = numerator.checked_mul(widen(window)) else {
        return None;
    };
    if up {
        divide_up(numerator, denominator)
    } else {
        numerator.checked_div(denominator)
    }
}

/// Gives the thresholds of a monitor of `monitored` against `reference` (section 56.5.2,
/// SPH-CHIP-S32K3-047): a window of 100 µs of the reference clock, HFREF the count of the fastest
/// monitored clock against the slowest reference, rounded up, plus three counts, and LFREF the count
/// of the slowest monitored clock against the fastest reference, rounded down, minus three counts.
/// Gives `None` when a value is outside the range of its field.
pub const fn thresholds(
    monitored: MonitoredClock,
    reference: MonitoredClock,
) -> Option<Thresholds> {
    let Some(reference_count) = reference.hz.checked_div(WINDOWS_PER_SECOND) else {
        return None;
    };
    if reference_count == 0 || reference_count > 0xFFFF {
        return None;
    }
    let (variation, reference_variation) = (
        widen(monitored.variation_ppm),
        widen(reference.variation_ppm),
    );
    let (Some(fast), Some(slow), Some(fast_reference), Some(slow_reference)) = (
        PPM.checked_add(variation),
        PPM.checked_sub(variation),
        PPM.checked_add(reference_variation),
        PPM.checked_sub(reference_variation),
    ) else {
        return None;
    };
    let (hz, reference_hz) = (monitored.hz, reference.hz);
    let (Some(high), Some(low)) = (
        scaled_count(
            (hz, fast),
            (reference_hz, slow_reference),
            reference_count,
            true,
        ),
        scaled_count(
            (hz, slow),
            (reference_hz, fast_reference),
            reference_count,
            false,
        ),
    ) else {
        return None;
    };
    let (Some(high), Some(low)) = (
        high.checked_add(MODULE_COUNTS),
        low.checked_sub(MODULE_COUNTS),
    ) else {
        return None;
    };
    let (Some(high), Some(low)) = (narrow(high), narrow(low)) else {
        return None;
    };
    if high > HFREF_MAX || low < LFREF_MIN {
        return None;
    }
    Some(Thresholds {
        reference_count,
        high,
        low,
    })
}

/// Gives CMU_0, CMU_3 and CMU_4 for a board with a crystal of `crystal_hz`, in this order, or `None`
/// when a monitor has no thresholds (SPH-CHIP-S32K3-045, SPH-CHIP-S32K3-047). CORE_CLK comes from the
/// crystal through the PLL, so CMU_3 sees only the variation of the PLL.
pub const fn clock_monitors(crystal_hz: u32) -> Option<[Monitor; 3]> {
    let crystal = MonitoredClock {
        hz: crystal_hz,
        variation_ppm: CRYSTAL_VARIATION_PPM,
    };
    let core = MonitoredClock {
        hz: PROCESSOR_HZ,
        variation_ppm: PLL_VARIATION_PPM,
    };
    let reference_crystal = MonitoredClock {
        hz: crystal_hz,
        variation_ppm: 0,
    };
    let platform = MonitoredClock {
        hz: AIPS_PLAT_HZ,
        variation_ppm: CRYSTAL_VARIATION_PPM.saturating_add(PLL_VARIATION_PPM),
    };
    let (Some(cmu_0), Some(cmu_3), Some(cmu_4)) = (
        thresholds(crystal, FIRC),
        thresholds(core, reference_crystal),
        thresholds(platform, FIRC),
    ) else {
        return None;
    };
    Some([
        Monitor {
            base: CMU_0,
            thresholds: cmu_0,
            interrupts: IER_SYNCHRONOUS,
        },
        Monitor {
            base: CMU_3,
            thresholds: cmu_3,
            interrupts: 0,
        },
        Monitor {
            base: CMU_4,
            thresholds: cmu_4,
            interrupts: 0,
        },
    ])
}

/// The steps of the test and the start of a monitor. The target build gives each step its register
/// access.
pub trait MonitorSteps {
    /// Writes RCCR, HTCR, LTCR and IER of the stopped monitor at `base`, clears its events, and sets
    /// GCR.FCE.
    fn start(&mut self, base: usize, thresholds: Thresholds, interrupts: u32);
    /// Waits a bounded time for each event of `events` in SR of the monitor at `base`, and tells
    /// whether they came.
    fn events_arrived(&mut self, base: usize, events: u32) -> bool;
    /// Waits a bounded time for SR.RS, clears GCR.FCE, clears the events, and tells whether the
    /// monitor stopped.
    fn stop(&mut self, base: usize) -> bool;
    /// Reads the events of SR of the monitor at `base`.
    fn events(&mut self, base: usize) -> u32;
}

/// Tests one monitor (SPH-CHIP-S32K3-048): a run with a high threshold below the count of a healthy
/// clock, which must set FHH, then a run with a low threshold above it, which must set FLL, each with
/// no interrupt, so that the test changes no clock and raises nothing. Gives false at the first
/// result that does not hold, and leaves the monitor stopped when it passes.
fn test_monitor<S: MonitorSteps>(steps: &mut S, monitor: &Monitor) -> bool {
    let t = monitor.thresholds;
    let high_below = Thresholds {
        high: t.low.checked_div(2).unwrap_or(0),
        low: LFREF_MIN,
        ..t
    };
    steps.start(monitor.base, high_below, 0);
    if !steps.events_arrived(monitor.base, SR_FHH) || !steps.stop(monitor.base) {
        return false;
    }
    let low_above = Thresholds {
        high: HFREF_MAX,
        low: t.high.saturating_mul(2),
        ..t
    };
    steps.start(monitor.base, low_above, 0);
    steps.events_arrived(monitor.base, SR_FLL) && steps.stop(monitor.base)
}

/// Tests each monitor of `monitors` and then starts it with its thresholds and its interrupts
/// (SPH-CHIP-S32K3-048, SPH-CHIP-S32K3-045). The first monitor that fails ends the tests, and no
/// later monitor runs.
pub fn test_and_start_monitors<S: MonitorSteps>(steps: &mut S, monitors: &[Monitor]) -> bool {
    for monitor in monitors {
        if !test_monitor(steps, monitor) {
            return false;
        }
        steps.start(monitor.base, monitor.thresholds, monitor.interrupts);
    }
    true
}

/// Tells whether no monitor of `monitors` holds an event: the self-test step of the clock monitors
/// (SPH-CHIP-S32K3-046).
pub fn clocks_hold<S: MonitorSteps>(steps: &mut S, monitors: &[Monitor]) -> bool {
    let mut quiet = true;
    for monitor in monitors {
        quiet &= steps.events(monitor.base) & SR_EVENTS == 0;
    }
    quiet
}

#[cfg(test)]
mod tests;
