// @relation(SPH-LIB-DEV-030, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The bit timing of the MCP2518FD: the encoding of C1NBTCFG and C1DBTCFG, and the presets for a
//! 40 MHz crystal without the PLL.
//!
//! Each field of the registers holds a length less one (registers 3-8 and 3-9, p. 28 to 30). This
//! module holds each value as the length, and does the subtraction in one place.

/// A bit timing in time quanta. Each value is the length, not the register value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub struct BitTiming {
    /// The system clock periods of one time quantum.
    pub prescaler: u32,
    /// The time quanta after the synchronisation segment and before the sample point: the
    /// propagation segment and phase segment 1.
    pub segment1: u32,
    /// The time quanta after the sample point: phase segment 2.
    pub segment2: u32,
    /// The resynchronisation jump width in time quanta.
    pub jump_width: u32,
}

/// The largest length of each field of C1NBTCFG: prescaler, segment 1, segment 2, jump width.
const NOMINAL_LIMITS: (u32, u32, u32, u32) = (256, 256, 128, 128);
/// The largest length of each field of C1DBTCFG: prescaler, segment 1, segment 2, jump width.
const DATA_LIMITS: (u32, u32, u32, u32) = (256, 32, 16, 16);

/// The time quanta of each preset bit: 1 + 16 + 3.
const PRESET_QUANTA: (u32, u32, u32) = (16, 3, 3);

impl BitTiming {
    /// Gives the preset for `kbit_s` kilobits per second from a 40 MHz system clock: 20 time quanta
    /// in each bit and the sample point at 85 %. Gives `None` for a bit rate other than 125, 250,
    /// 500 and 1000 kbit/s.
    pub fn preset_40mhz(kbit_s: u32) -> Option<BitTiming> {
        let prescaler = match kbit_s {
            1000 => 2,
            500 => 4,
            250 => 8,
            125 => 16,
            _ => return None,
        };
        let (segment1, segment2, jump_width) = PRESET_QUANTA;
        Some(BitTiming {
            prescaler,
            segment1,
            segment2,
            jump_width,
        })
    }

    /// Gives the value of C1NBTCFG, or `None` when a field cannot hold its value or the jump width
    /// is longer than phase segment 2.
    pub fn nbtcfg(self) -> Option<u32> {
        self.encode(NOMINAL_LIMITS)
    }

    /// Gives the value of C1DBTCFG, or `None` when a field cannot hold its value or the jump width
    /// is longer than phase segment 2.
    pub fn dbtcfg(self) -> Option<u32> {
        self.encode(DATA_LIMITS)
    }

    /// Gives the bit timing that a value of C1NBTCFG or C1DBTCFG holds. The fields of C1DBTCFG are
    /// narrower, and their unused bits read 0, so one decode serves both registers.
    pub fn from_register(value: u32) -> BitTiming {
        let [brp, tseg1, tseg2, sjw] = value.to_be_bytes();
        BitTiming {
            prescaler: length(brp),
            segment1: length(tseg1),
            segment2: length(tseg2 & 0x7F),
            jump_width: length(sjw & 0x7F),
        }
    }

    /// Gives the time quanta of one bit: the synchronisation segment and both segments.
    pub fn quanta(self) -> Option<u32> {
        self.segment1.checked_add(self.segment2)?.checked_add(1)
    }

    /// Gives the bit rate in bit/s from the system clock `clock_hz`, rounded down. Gives `None`
    /// when a length is zero or the product overflows.
    pub fn bit_rate(self, clock_hz: u32) -> Option<u32> {
        let clocks = self.quanta()?.checked_mul(self.prescaler)?;
        clock_hz.checked_div(clocks)
    }

    /// Gives the sample point in thousandths of the bit, rounded down.
    pub fn sample_point_permille(self) -> Option<u32> {
        let before = self.segment1.checked_add(1)?.checked_mul(1000)?;
        before.checked_div(self.quanta()?)
    }

    fn encode(self, limits: (u32, u32, u32, u32)) -> Option<u32> {
        if self.jump_width > self.segment2 {
            return None;
        }
        let brp = field(self.prescaler, limits.0)?;
        let tseg1 = field(self.segment1, limits.1)?;
        let tseg2 = field(self.segment2, limits.2)?;
        let sjw = field(self.jump_width, limits.3)?;
        Some((brp << 24) | (tseg1 << 16) | (tseg2 << 8) | sjw)
    }
}

/// Gives the length that a register field holds: the field plus one. A field of 8 bits gives at
/// most 256, so the sum cannot overflow.
fn length(field: u8) -> u32 {
    u32::from(field).saturating_add(1)
}

/// Gives `length - 1` when `length` is from 1 to `limit`.
fn field(length: u32, limit: u32) -> Option<u32> {
    if length > limit {
        return None;
    }
    length.checked_sub(1)
}
