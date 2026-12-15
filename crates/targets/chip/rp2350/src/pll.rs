// @relation(SPH-CHIP-RP2350-011, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The settings of PLL_SYS and PLL_USB for the clocks of the USB controller (SPH-CHIP-RP2350-011,
//! RP2350 datasheet, section 8.6).
//!
//! A PLL multiplies the crystal by its feedback divider to a VCO frequency of 750 MHz to 1600 MHz,
//! and divides the VCO frequency by its two post dividers, each 1 to 7.

/// The setting of one PLL, with a reference divider of 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PllSetting {
    /// FBDIV_INT: the feedback divider, 16 to 320.
    pub feedback: u32,
    /// PRIM.POSTDIV1.
    pub post1: u32,
    /// PRIM.POSTDIV2.
    pub post2: u32,
}

impl PllSetting {
    /// The value of the PRIM register.
    pub const fn prim(&self) -> u32 {
        (self.post1 << 16) | (self.post2 << 12)
    }
}

/// The VCO frequency of PLL_SYS, for 150 MHz with post dividers 5 and 2.
const SYS_VCO_HZ: u32 = 1_500_000_000;
/// The VCO frequency of PLL_USB, for 48 MHz with post dividers 5 and 5.
const USB_VCO_HZ: u32 = 1_200_000_000;

/// The frequency of clk_sys from PLL_SYS.
pub const SYS_HZ: u32 = 150_000_000;
/// The frequency of clk_usb from PLL_USB.
pub const USB_HZ: u32 = 48_000_000;

/// Gives the setting for a VCO frequency from a crystal, or `None` when the crystal does not divide
/// the VCO frequency into a feedback divider of 16 to 320, or is below 5 MHz.
const fn setting(crystal_hz: u32, vco_hz: u32, post1: u32, post2: u32) -> Option<PllSetting> {
    if crystal_hz < 5_000_000 {
        return None;
    }
    let Some(feedback) = vco_hz.checked_div(crystal_hz) else {
        return None;
    };
    let Some(product) = feedback.checked_mul(crystal_hz) else {
        return None;
    };
    if product != vco_hz || feedback < 16 || feedback > 320 {
        return None;
    }
    Some(PllSetting {
        feedback,
        post1,
        post2,
    })
}

/// The setting of PLL_SYS for clk_sys at [`SYS_HZ`].
pub const fn sys_setting(crystal_hz: u32) -> Option<PllSetting> {
    setting(crystal_hz, SYS_VCO_HZ, 5, 2)
}

/// The setting of PLL_USB for clk_usb at [`USB_HZ`].
pub const fn usb_setting(crystal_hz: u32) -> Option<PllSetting> {
    setting(crystal_hz, USB_VCO_HZ, 5, 5)
}
