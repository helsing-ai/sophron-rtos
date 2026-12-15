// @relation(SPH-DRV-STM32L4-002, SPH-DRV-STM32L4-003, scope=file, role=Implements)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The bit timing of the bxCAN (RM0394 Rev 5, section 45.7.7, pages 1514 and 1515).
//!
//! A bit is one time quantum of SYNC_SEG, then BS1, then BS2. The sample point is at the end of
//! BS1. A time quantum is BRP + 1 periods of the kernel clock, which is PCLK1. CAN_BTR holds each
//! length less one: BRP in 10 bits, TS1 in 4 bits, TS2 in 3 bits and SJW in 2 bits (page 1528).

use crate::regs::BTR_FIELDS;

/// The lowest bit rate that [`BitTiming::compute`] gives a timing for. The bound of each wait of the
/// driver, [`MAX_POLLS`](crate::MAX_POLLS), covers the longest frame at this rate
/// (SPH-DRV-STM32L4-002).
pub const MIN_BIT_RATE: u32 = 125_000;
/// The time quanta of a bit that [`BitTiming::compute`] gives. Eight or more give a sample point
/// resolution of 12.5 % or better (SPH-DRV-STM32L4-002).
pub const QUANTA: (u32, u32) = (8, 25);
/// The sample point window in thousandths of the bit (SPH-DRV-STM32L4-001).
pub const SAMPLE_POINT: (u32, u32) = (750, 875);
/// The prescaler that CAN_BTR.BRP holds.
pub const PRESCALER: (u32, u32) = (1, 1024);
/// The time quanta of BS1 that CAN_BTR.TS1 holds.
pub const SEGMENT1: (u32, u32) = (1, 16);
/// The time quanta of BS2 that CAN_BTR.TS2 holds.
pub const SEGMENT2: (u32, u32) = (1, 8);
/// The time quanta of the resynchronisation jump width that CAN_BTR.SJW holds.
pub const JUMP_WIDTH: (u32, u32) = (1, 4);
/// The shortest BS2 that [`BitTiming::compute`] gives, so that the jump width, BS2 less one, is at
/// least one time quantum (SPH-DRV-STM32L4-002).
pub const MIN_COMPUTED_SEGMENT2: u32 = 2;

/// A bit timing in time quanta. Each value is the length, not the register value less one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BitTiming {
    /// The kernel clock periods of one time quantum: BRP + 1.
    pub prescaler: u32,
    /// The time quanta of BS1: TS1 + 1.
    pub segment1: u32,
    /// The time quanta of BS2: TS2 + 1.
    pub segment2: u32,
    /// The time quanta of the resynchronisation jump width: SJW + 1.
    pub jump_width: u32,
}

impl BitTiming {
    /// Computes the bit timing of `bit_rate` from the kernel clock `kernel_hz`, with the sample
    /// point nearest to `sample_permille` thousandths of the bit (SPH-DRV-STM32L4-002).
    ///
    /// The timing gives the bit rate with no error, has 8 to 25 time quanta, a BS2 of 2 to 8 time
    /// quanta, a jump width of BS2 less one time quantum and at most 4, and a sample point inside
    /// [`SAMPLE_POINT`]. Of two timings at the same distance from the requested sample point, the
    /// timing with more time quanta wins, and of two with the same time quanta, the timing with the
    /// longer BS2. Gives `None` when the requested sample point is outside [`SAMPLE_POINT`], when
    /// the bit rate is below [`MIN_BIT_RATE`], or when no timing obeys these rules.
    pub fn compute(kernel_hz: u32, bit_rate: u32, sample_permille: u32) -> Option<BitTiming> {
        if sample_permille < SAMPLE_POINT.0 || sample_permille > SAMPLE_POINT.1 {
            return None;
        }
        if bit_rate < MIN_BIT_RATE {
            return None;
        }
        let Some(clocks) = exact_division(kernel_hz, bit_rate) else {
            return None;
        };
        let mut best = None;
        for count in (QUANTA.0..=QUANTA.1).rev() {
            let Some(prescaler) = exact_division(clocks, count) else {
                continue;
            };
            best = best_of_count(prescaler, count, sample_permille, best);
        }
        best
    }

    /// Gives the time quanta of one bit.
    pub fn quanta(self) -> u32 {
        self.segment1
            .saturating_add(self.segment2)
            .saturating_add(1)
    }

    /// Gives the kernel clock periods of one bit.
    pub fn bit_clocks(self) -> u32 {
        self.quanta().saturating_mul(self.prescaler)
    }

    /// Gives the sample point in thousandths of the bit, rounded down.
    pub fn sample_permille(self) -> u32 {
        let before = self.segment1.saturating_add(1).saturating_mul(1000);
        before.checked_div(self.quanta()).unwrap_or(0)
    }

    /// Gives the value of CAN_BTR with SILM and LBKM at 0, or `None` when a field cannot hold its
    /// length, when the jump width is not smaller than BS2, or when the sample point is outside
    /// [`SAMPLE_POINT`] (SPH-DRV-STM32L4-003).
    pub fn btr(self) -> Option<u32> {
        let Some((prescaler, segment1, segment2, jump)) = self.fields() else {
            return None;
        };
        let jump_short = self.jump_width < self.segment2;
        if !(jump_short && self.sample_in_window()) {
            return None;
        }
        Some(((jump << 24) | (segment2 << 20) | (segment1 << 16) | prescaler) & BTR_FIELDS)
    }

    /// Gives each register field, the length less one, when each length is inside its range.
    fn fields(self) -> Option<(u32, u32, u32, u32)> {
        let (Some(prescaler), Some(segment1), Some(segment2), Some(jump)) = (
            field(self.prescaler, PRESCALER),
            field(self.segment1, SEGMENT1),
            field(self.segment2, SEGMENT2),
            field(self.jump_width, JUMP_WIDTH),
        ) else {
            return None;
        };
        Some((prescaler, segment1, segment2, jump))
    }

    /// Tells whether the sample point is inside [`SAMPLE_POINT`], with no rounding.
    fn sample_in_window(self) -> bool {
        let before = self.segment1.saturating_add(1).saturating_mul(1000);
        let quanta = self.quanta();
        let late_enough = before >= SAMPLE_POINT.0.saturating_mul(quanta);
        let early_enough = before <= SAMPLE_POINT.1.saturating_mul(quanta);
        late_enough && early_enough
    }

    /// Gives the distance of the sample point from `sample_permille`, multiplied by the time quanta
    /// of the bit, so that two distances compare with no division.
    fn scaled_distance(self, sample_permille: u32) -> u32 {
        let before = self.segment1.saturating_add(1).saturating_mul(1000);
        let wanted = sample_permille.saturating_mul(self.quanta());
        before.abs_diff(wanted)
    }

    /// Tells whether the sample point is nearer to `sample_permille` than the sample point of
    /// `other`.
    fn nearer_than(self, other: BitTiming, sample_permille: u32) -> bool {
        let own = u64::from(self.scaled_distance(sample_permille));
        let theirs = u64::from(other.scaled_distance(sample_permille));
        own.saturating_mul(u64::from(other.quanta()))
            < theirs.saturating_mul(u64::from(self.quanta()))
    }
}

/// Gives the best timing of `best` and each timing of `count` time quanta with `prescaler`. The
/// longer BS2 goes first, so that it wins a tie.
fn best_of_count(
    prescaler: u32,
    count: u32,
    sample_permille: u32,
    mut best: Option<BitTiming>,
) -> Option<BitTiming> {
    for segment2 in (MIN_COMPUTED_SEGMENT2..=SEGMENT2.1).rev() {
        let Some(candidate) = split(prescaler, count, segment2) else {
            continue;
        };
        if candidate.btr().is_none() {
            continue;
        }
        if is_better(candidate, best, sample_permille) {
            best = Some(candidate);
        }
    }
    best
}

/// Tells whether `candidate` is better than `best`: there is no best yet, or its sample point is
/// strictly nearer.
fn is_better(candidate: BitTiming, best: Option<BitTiming>, sample_permille: u32) -> bool {
    let Some(best) = best else {
        return true;
    };
    candidate.nearer_than(best, sample_permille)
}

/// Splits a bit of `count` time quanta into SYNC_SEG, BS1 and a BS2 of `segment2`, with the jump
/// width BS2 less one and at most [`JUMP_WIDTH`]. Gives `None` when BS1 would be shorter than one
/// time quantum.
fn split(prescaler: u32, count: u32, segment2: u32) -> Option<BitTiming> {
    let Some(segment1) = count
        .checked_sub(1)
        .and_then(|rest| rest.checked_sub(segment2))
    else {
        return None;
    };
    if segment1 < SEGMENT1.0 {
        return None;
    }
    let jump_width = segment2.saturating_sub(1).min(JUMP_WIDTH.1);
    Some(BitTiming {
        prescaler,
        segment1,
        segment2,
        jump_width,
    })
}

/// Gives the register field of `length`, the length less one, when `length` is inside `range`.
fn field(length: u32, range: (u32, u32)) -> Option<u32> {
    if length < range.0 || length > range.1 {
        return None;
    }
    length.checked_sub(1)
}

/// Gives `dividend / divisor` when the division leaves no remainder and the quotient is not zero.
fn exact_division(dividend: u32, divisor: u32) -> Option<u32> {
    let (Some(0), Some(quotient)) = (dividend.checked_rem(divisor), dividend.checked_div(divisor))
    else {
        return None;
    };
    if quotient == 0 {
        return None;
    }
    Some(quotient)
}

#[cfg(test)]
mod tests;
