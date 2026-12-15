// @relation(SPH-CHIP-L4-014, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The reset flags of RCC_CSR (SPH-CHIP-L4-014). The flags survive each reset but a power reset, and only
//! a write of 1 to RMVF clears them (RM0394, section 6.4.29). Earlier code can read IWDGRSTF to decide
//! whether it holds in update mode, so a flag that the image does not clear makes a later reset look
//! like a watchdog reset.

use crate::bus::Bus;
use crate::registers::RCC_CSR;

/// RCC_CSR.RMVF, bit 23: a write of 1 clears the reset flags (RM0394, section 6.4.29).
pub const CSR_RMVF: u32 = 1 << 23;
/// The reset flags, RCC_CSR bits 31 to 24: FWRSTF (24) to LPWRRSTF (31).
pub const CSR_FLAGS: u32 = 0xFF << 24;
/// RCC_CSR.OBLRSTF, bit 25: an option byte loader reset.
pub const CSR_OBLRSTF: u32 = 1 << 25;
/// RCC_CSR.PINRSTF, bit 26: a reset from the NRST pin.
pub const CSR_PINRSTF: u32 = 1 << 26;
/// RCC_CSR.BORRSTF, bit 27: a brown-out reset, which a power-on also gives.
pub const CSR_BORRSTF: u32 = 1 << 27;
/// RCC_CSR.SFTRSTF, bit 28: a software reset.
pub const CSR_SFTRSTF: u32 = 1 << 28;
/// RCC_CSR.IWDGRSTF, bit 29: an independent watchdog reset.
pub const CSR_IWDGRSTF: u32 = 1 << 29;
/// RCC_CSR.WWDGRSTF, bit 30: a window watchdog reset.
pub const CSR_WWDGRSTF: u32 = 1 << 30;
/// RCC_CSR.LPWRRSTF, bit 31: a low-power reset.
pub const CSR_LPWRRSTF: u32 = 1 << 31;

/// Clears the reset flags with a write of RMVF that keeps each other bit of RCC_CSR (SPH-CHIP-L4-014).
pub fn clear_reset_flags<B: Bus>(bus: &mut B) {
    let csr = bus.read(RCC_CSR);
    bus.write(RCC_CSR, (csr & !CSR_FLAGS) | CSR_RMVF);
}

#[cfg(test)]
mod tests;
