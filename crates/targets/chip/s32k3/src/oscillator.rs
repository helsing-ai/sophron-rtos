// @relation(SPH-CHIP-S32K3-004, SPH-PORT-075, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The external oscillator and the PLL setting of the S32K3 (SPH-CHIP-S32K3-004). The PLL multiplies
//! the oscillator to a VCO of 960 MHz, and PHI0 divides it by 4 to the processor clock of 240 MHz
//! (S32K3 reference manual, section 24.7.2.3, Table 155).

/// The VCO frequency of the PLL.
pub const VCO_HZ: u32 = 960_000_000;
/// The processor clock: PLL_PHI0.
pub const PROCESSOR_HZ: u32 = 240_000_000;
/// The divider of PLL_PHI0.
pub const PHI0_DIVIDER: u32 = 4;
/// The lowest and highest frequency of FXOSC in crystal mode (S32K3 data sheet, Table 45).
const MIN_CRYSTAL_HZ: u32 = 8_000_000;
const MAX_CRYSTAL_HZ: u32 = 40_000_000;

/// The external oscillator of a board: the crystal of FXOSC (SPH-PORT-075).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Oscillator {
    /// The frequency of the crystal in hertz.
    pub frequency_hz: u32,
}

/// Gives the integer multiplier of the PLL (PLLDV.MFI) for a crystal, with a reference divider of 1,
/// or `None` when the crystal does not divide the VCO frequency into a whole number.
pub const fn multiplier(frequency_hz: u32) -> Option<u32> {
    let Some(quotient) = VCO_HZ.checked_div(frequency_hz) else {
        return None;
    };
    let Some(product) = quotient.checked_mul(frequency_hz) else {
        return None;
    };
    if product != VCO_HZ {
        return None;
    }
    Some(quotient)
}

/// Gives the oscillator of a board declaration, or `None` when the chip layer does not serve it: a
/// mode other than `crystal`, a frequency outside the range of FXOSC, or a frequency that does not
/// divide the VCO frequency (SPH-PORT-075, SPH-CHIP-S32K3-004).
pub const fn oscillator(frequency_hz: u32, mode: &str) -> Option<Oscillator> {
    let crystal = hs_sophron_shim_core::same_name(mode, "crystal");
    let in_range = frequency_hz >= MIN_CRYSTAL_HZ && frequency_hz <= MAX_CRYSTAL_HZ;
    if !crystal || !in_range {
        return None;
    }
    if multiplier(frequency_hz).is_none() {
        return None;
    }
    Some(Oscillator { frequency_hz })
}
