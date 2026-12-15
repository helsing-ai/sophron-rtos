// @relation(SPH-CHIP-RP2350-005, SPH-PORT-064, SPH-STK-010, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The bus permission of ACCESSCTRL (RP2350 datasheet, section 10.6). Each peripheral has one
//! register; its bit SU permits Secure unprivileged access when SP is also set. The chip layer sets
//! SU for each peripheral that a device region of the image table names, and clears it for each
//! other peripheral (SPH-CHIP-RP2350-005).

use hs_sophron_table::{REGION_DEVICE, RegionEntry};

/// The bit SU of an ACCESSCTRL register: Secure unprivileged access.
pub const ACCESS_SU: u32 = 1 << 2;
/// The value that each write of ACCESSCTRL carries in bits 16 to 31, except GPIO_NSMASK.
const PASSWORD: u32 = 0xacce_0000;

/// One peripheral of ACCESSCTRL: the offset of its register, and the base and size of the
/// peripheral.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Endpoint {
    /// The offset of the register in ACCESSCTRL.
    pub offset: u32,
    /// The base of the peripheral.
    pub base: u32,
    /// The size of the peripheral.
    pub size: u32,
}

const fn endpoint(offset: u32, base: u32, size: u32) -> Endpoint {
    Endpoint { offset, base, size }
}

/// The peripheral registers of ACCESSCTRL, from DMA (0x044) to CLOCKS (0x0c0). ROM, XIP, SRAM and
/// SYSINFO keep the access of reset: the memory protection unit divides them.
pub const ENDPOINTS: [Endpoint; 32] = [
    endpoint(0x044, 0x5000_0000, 0x1_0000), // DMA
    endpoint(0x048, 0x5010_0000, 0x2_0000), // USBCTRL
    endpoint(0x04c, 0x5020_0000, 0x1_0000), // PIO0
    endpoint(0x050, 0x5030_0000, 0x1_0000), // PIO1
    endpoint(0x054, 0x5040_0000, 0x1_0000), // PIO2
    endpoint(0x058, 0x5070_0000, 0x1_0000), // CORESIGHT_TRACE
    endpoint(0x05c, 0x4014_0000, 0x1_0000), // CORESIGHT_PERIPH
    endpoint(0x060, 0x4000_0000, 0x8000),   // SYSINFO
    endpoint(0x064, 0x4002_0000, 0x8000),   // RESETS
    endpoint(0x068, 0x4002_8000, 0x8000),   // IO_BANK0
    endpoint(0x06c, 0x4003_0000, 0x8000),   // IO_QSPI
    endpoint(0x070, 0x4003_8000, 0x8000),   // PADS_BANK0
    endpoint(0x074, 0x4004_0000, 0x8000),   // PADS_QSPI
    endpoint(0x078, 0x4006_8000, 0x8000),   // BUSCTRL
    endpoint(0x07c, 0x400a_0000, 0x8000),   // ADC
    endpoint(0x080, 0x400c_0000, 0x8000),   // HSTX
    endpoint(0x084, 0x4009_0000, 0x8000),   // I2C0
    endpoint(0x088, 0x4009_8000, 0x8000),   // I2C1
    endpoint(0x08c, 0x400a_8000, 0x8000),   // PWM
    endpoint(0x090, 0x4008_0000, 0x8000),   // SPI0
    endpoint(0x094, 0x4008_8000, 0x8000),   // SPI1
    endpoint(0x098, 0x400b_0000, 0x8000),   // TIMER0
    endpoint(0x09c, 0x400b_8000, 0x8000),   // TIMER1
    endpoint(0x0a0, 0x4007_0000, 0x8000),   // UART0
    endpoint(0x0a4, 0x4007_8000, 0x8000),   // UART1
    endpoint(0x0a8, 0x4012_0000, 0x2_0000), // OTP
    endpoint(0x0ac, 0x4016_0000, 0x8000),   // TBMAN
    endpoint(0x0b0, 0x4010_0000, 0x8000),   // POWMAN
    endpoint(0x0b4, 0x400f_0000, 0x8000),   // TRNG
    endpoint(0x0b8, 0x400f_8000, 0x8000),   // SHA256
    endpoint(0x0bc, 0x4000_8000, 0x8000),   // SYSCFG
    endpoint(0x0c0, 0x4001_0000, 0x8000),   // CLOCKS
];

/// Gives the endpoint of the register at `offset` of ACCESSCTRL, or `None` for a register that is not
/// in [`ENDPOINTS`].
pub const fn endpoint_at(offset: u32) -> Option<Endpoint> {
    let mut rest = ENDPOINTS.as_slice();
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one entry of `ENDPOINTS`.
    while let Some((endpoint, tail)) = rest.split_first() {
        if endpoint.offset == offset {
            return Some(*endpoint);
        }
        rest = tail;
    }
    None
}

/// Tells whether a device region of `regions` starts inside the peripheral of `endpoint`.
pub fn opened(endpoint: Endpoint, regions: &[RegionEntry]) -> bool {
    let mut owned = false;
    for region in regions {
        let device = region.attributes & REGION_DEVICE != 0;
        let inside =
            region.base >= endpoint.base && region.base.wrapping_sub(endpoint.base) < endpoint.size;
        owned |= device && inside;
    }
    owned
}

/// Gives the word to write to the register of `endpoint`, from its present value: the bit SU set
/// when a device region opens the peripheral, else clear, the other access bits kept, and the
/// password in bits 16 to 31 (SPH-CHIP-RP2350-005).
pub fn access_word(endpoint: Endpoint, present: u32, regions: &[RegionEntry]) -> u32 {
    let kept = present & 0xff & !ACCESS_SU;
    let su = if opened(endpoint, regions) {
        ACCESS_SU
    } else {
        0
    };
    PASSWORD | kept | su
}
