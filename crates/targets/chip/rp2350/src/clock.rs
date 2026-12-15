// @relation(SPH-CHIP-RP2350-003, SPH-CHIP-RP2350-004, SPH-SHIM-013, SPH-SHIM-014, SPH-PORT-075, SPH-CHIP-RP2350-028, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The time arithmetic of TIMER0 (SPH-CHIP-RP2350-004). TIMER0 counts microseconds in 64 bits, so
//! the time needs no extension in software.

/// TIMER0_IRQ_0: the interrupt of alarm 0 of TIMER0.
pub const ALARM_IRQ: u8 = 0;
/// The smallest distance of an alarm from the present time in microseconds. A shorter alarm can
/// pass before the write of ALARM0 arms it.
pub const MIN_ALARM_US: u64 = 2;
/// The largest distance of an alarm: ALARM0 compares the low 32 bits of the time. The shim core sets
/// an alarm again when it comes early (SPH-SHIM-014).
pub const MAX_ALARM_US: u64 = 0xffff_0000;

/// The offset of WAKE_EN0, the first clock enable register of CLOCKS. WAKE_EN1, SLEEP_EN0 and
/// SLEEP_EN1 follow it at each next word (RP2350 datasheet, section 8.1.7).
pub const CLOCK_ENABLES_OFFSET: usize = 0x0ac;

/// The reset value of each clock enable register of CLOCKS, in address order: WAKE_EN0, WAKE_EN1,
/// SLEEP_EN0 and SLEEP_EN1. Each enable resets to 1, and bit 31 of WAKE_EN1 and SLEEP_EN1 is reserved
/// (RP2350 datasheet, section 8.1.3.5). The SLEEP_EN registers gate each clock while both processors
/// wait in WFI or WFE (section 6.5.2), and a reset of the processor does not reset them
/// (SPH-CHIP-RP2350-028).
pub const CLOCK_ENABLES: [u32; 4] = [0xFFFF_FFFF, 0x7FFF_FFFF, 0xFFFF_FFFF, 0x7FFF_FFFF];

/// Gives the number of clk_ref cycles in one tick of 1 µs, from the crystal frequency, or `None`
/// for a crystal that is not a whole number of megahertz from 1 MHz to 50 MHz (SPH-CHIP-RP2350-003).
pub const fn ticks_per_us(crystal_hz: u32) -> Option<u32> {
    let mut mhz: u32 = 1;
    // HA-ALLOW(HA-BOUNDED-LOOP): at most 50 passes, one for each frequency of the range.
    while mhz <= 50 {
        if crystal_hz == mhz.saturating_mul(1_000_000) {
            return Some(mhz);
        }
        mhz = mhz.saturating_add(1);
    }
    None
}

/// The external oscillator of a board: a crystal that XOSC starts (SPH-PORT-075).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Oscillator {
    /// The frequency of the crystal in hertz.
    pub frequency_hz: u32,
}

/// The highest crystal frequency of FREQ_RANGE 1_15MHZ, the range that the chip layer sets in
/// XOSC_CTRL (RP2350 datasheet, section 8.2).
const MAX_CRYSTAL_HZ: u32 = 15_000_000;

/// Gives the oscillator of a board declaration, or `None` when the chip layer does not serve it: a
/// mode other than `crystal`, a frequency above 15 MHz, or a frequency that is not a whole number of
/// megahertz, which gives no whole tick of 1 µs (SPH-PORT-075, SPH-CHIP-RP2350-003).
pub const fn oscillator(frequency_hz: u32, mode: &str) -> Option<Oscillator> {
    let crystal = hs_sophron_shim_core::same_name(mode, "crystal");
    let in_range = frequency_hz <= MAX_CRYSTAL_HZ;
    if !crystal || !in_range {
        return None;
    }
    if ticks_per_us(frequency_hz).is_none() {
        return None;
    }
    Some(Oscillator { frequency_hz })
}

/// Gives the value of ALARM0 for an alarm at `at_us` when the time is `now_us`: at least
/// [`MIN_ALARM_US`] and at most [`MAX_ALARM_US`] after the present time, as the low 32 bits.
pub fn alarm_target(now_us: u64, at_us: u64) -> (u64, u32) {
    let earliest = now_us.saturating_add(MIN_ALARM_US);
    let latest = now_us.saturating_add(MAX_ALARM_US);
    // `clamp` panics when its minimum is above its maximum. `earliest` is never above `latest`, but
    // the compiler cannot show that, and keeps the panic in the image.
    let target = at_us.max(earliest).min(latest);
    let low = u32::try_from(target & u64::from(u32::MAX)).unwrap_or(0);
    (target, low)
}
