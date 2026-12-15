// @relation(SPH-CHIP-S32K3-016, SPH-CHIP-S32K3-017, SPH-CHIP-S32K3-018, SPH-CHIP-S32K3-019, SPH-CHIP-S32K3-020, SPH-CHIP-S32K3-021, SPH-CHIP-S32K3-022, SPH-PORT-084, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The values of the GMAC of the S32K358 that the chip layer writes: the pins of the RMII signals
//! (SPH-CHIP-S32K3-017), the interface select (SPH-CHIP-S32K3-018), the words of the clock muxes
//! of its RMII clocks (SPH-CHIP-S32K3-019) and the bus clock that the driver takes
//! (SPH-CHIP-S32K3-021). The register access is in the target build only.

use crate::peripherals::PinFunction;
use crate::pins::{MSCR_IBE, MSCR_OBE};

/// The frequency of `AIPS_PLAT_CLK`, the bus clock of the GMAC: 240 MHz divided by 2 in clock
/// option A+ (S32K3 reference manual, section 24.6.1.1.3, figure 80, and table 155).
pub const AIPS_PLAT_HZ: u32 = 120_000_000;

/// MSCR.DSE: the drive strength of a pad that has it (section 10.6.20).
pub const MSCR_DSE: u32 = 1 << 8;

/// The interrupt of the GMAC that the network task owns: the common interrupt of GMAC0, which
/// follows the receive and the transmit interrupts of channel 0 (interrupt map; section 76.17.329).
pub const GMAC_IRQ: u8 = 224;

/// The RMII pins of the GMAC (SPH-CHIP-S32K3-017), from the S32K358 IO signal table. An IMCR index is
/// the number of the table minus 512. PTD16 and PTD17 are GPIO-STANDARD pads, which have no `DSE`;
/// each other output is a GPIO-FAST or a GPIO-STANDARD-PLUS pad.
pub const GMAC_PINS: [PinFunction; 9] = [
    // MDC on PTD17, SSS 0b0011.
    PinFunction {
        pin: 113,
        mscr: MSCR_OBE | 0b0011,
        input: None,
    },
    // MDIO on PTD16: the output SSS 0b0011, the input IMCR 803 with source 0b0010.
    PinFunction {
        pin: 112,
        mscr: MSCR_OBE | MSCR_IBE | 0b0011,
        input: Some((291, 0b0010)),
    },
    // TXD0 on PTC18, SSS 0b0001.
    PinFunction {
        pin: 82,
        mscr: MSCR_OBE | MSCR_DSE | 0b0001,
        input: None,
    },
    // TXD1 on PTB29, SSS 0b1000.
    PinFunction {
        pin: 61,
        mscr: MSCR_OBE | MSCR_DSE | 0b1000,
        input: None,
    },
    // TX_EN on PTE9, SSS 0b0110.
    PinFunction {
        pin: 137,
        mscr: MSCR_OBE | MSCR_DSE | 0b0110,
        input: None,
    },
    // REF_CLK on PTC19: IMCR 808 with source 0b0110.
    PinFunction {
        pin: 83,
        mscr: MSCR_IBE,
        input: Some((296, 0b0110)),
    },
    // RXD0 on PTC14: IMCR 806 with source 0b0100.
    PinFunction {
        pin: 78,
        mscr: MSCR_IBE,
        input: Some((294, 0b0100)),
    },
    // RXD1 on PTB24: IMCR 807 with source 0b0100.
    PinFunction {
        pin: 56,
        mscr: MSCR_IBE,
        input: Some((295, 0b0100)),
    },
    // CRS_DV on PTC15: IMCR 804 with source 0b0010.
    PinFunction {
        pin: 79,
        mscr: MSCR_IBE,
        input: Some((292, 0b0010)),
    },
];

/// `DCMRWF1.MAC_CONF_SEL`: bits 7:6 (section 38.2.48).
pub const MAC_CONF_SEL_MASK: u32 = 0b11 << 6;
/// `DCMRWF1.MAC_CONF_SEL` = 0b10: RMII.
pub const MAC_CONF_SEL_RMII: u32 = 0b10 << 6;

/// Gives `DCMRWF1` from its value `dcmrwf1` with RMII selected and each other bit kept
/// (SPH-CHIP-S32K3-018).
pub const fn rmii_selected(dcmrwf1: u32) -> u32 {
    (dcmrwf1 & !MAC_CONF_SEL_MASK) | MAC_CONF_SEL_RMII
}

/// `MUX_n_CSC` for source 24, `GMAC0_MII_RMII_RGMII_TX_CLK`, with `CLK_SW` (section 25.5.43).
pub const MUX_CSC_RMII: u32 = (24 << 24) | (1 << 2);
/// `MUX_n_CSS` mask of `SELSTAT` and `SWTRG` (section 25.5.44).
pub const MUX_CSS_STATUS_MASK: u32 = (0x1F << 24) | (0b111 << 17);
/// `MUX_n_CSS` after a switch to source 24 that succeeded: `SELSTAT` = 24, `SWTRG` = 0b001.
pub const MUX_CSS_RMII: u32 = (24 << 24) | (0b001 << 17);
/// A divider word of `MUX_n_DC_0` with `DE` and a ratio of 1, for mux 9 (section 25.5.45).
pub const MUX_DC_BY_ONE: u32 = 1 << 31;

/// Gives the word of `MUX_7_DC_0` and `MUX_8_DC_0` for a link of `speed_mbps`: `DE` and a ratio of 2
/// at 100 Mbit/s (25 MHz) or of 20 at 10 Mbit/s (2.5 MHz), from the 50 MHz reference clock
/// (SPH-CHIP-S32K3-019). Gives `None` for another speed.
pub const fn rmii_divider(speed_mbps: u32) -> Option<u32> {
    // DIV holds the ratio minus one.
    if speed_mbps == 100 {
        return Some((1 << 31) | (1 << 16));
    }
    if speed_mbps == 10 {
        return Some((1 << 31) | (19 << 16));
    }
    None
}

/// Tells whether a status word of `MUX_n_CSS` shows a switch to the RMII clock that succeeded
/// (SPH-CHIP-S32K3-020).
pub const fn switched_to_rmii(css: u32) -> bool {
    css & MUX_CSS_STATUS_MASK == MUX_CSS_RMII
}
