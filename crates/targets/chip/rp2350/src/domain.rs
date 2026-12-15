// @relation(SPH-CHIP-RP2350-012, SPH-CHIP-RP2350-013, SPH-MC-020, SPH-MC-022, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The domain of core 1 in ACCESSCTRL (RP2350 datasheet, section 10.6): the bus registers that core 1
//! can pass, and the value of each register of ACCESSCTRL that core 0 writes before it starts core 1
//! (SPH-CHIP-RP2350-013). The values are here for the host tests; the module `start` writes them,
//! locks them and reads them back.

use crate::access::{access_word, endpoint_at};
use hs_sophron_table::RegionEntry;

/// The value that each write of ACCESSCTRL carries in bits 16 to 31, except GPIO_NSMASK.
pub const PASSWORD: u32 = 0xacce_0000;
/// The offset of FORCE_CORE_NS, and its bit for core 1: each access of core 1 is Non-secure.
pub const FORCE_CORE_NS: u32 = 0x004;
/// FORCE_CORE_NS.CORE1.
pub const FORCE_CORE1_NS: u32 = 1 << 1;
/// The offsets of GPIO_NSMASK0 and GPIO_NSMASK1: a clear bit keeps the pin from Non-secure code.
pub const GPIO_NSMASK: [u32; 2] = [0x00c, 0x010];

/// The bits of a bus register (RP2350 datasheet, table 952).
pub const BUS_DBG: u32 = 1 << 7;
/// The DMA may pass.
pub const BUS_DMA: u32 = 1 << 6;
/// Core 1 may pass.
pub const BUS_CORE1: u32 = 1 << 5;
/// Core 0 may pass.
pub const BUS_CORE0: u32 = 1 << 4;
/// Secure privileged access.
pub const BUS_SP: u32 = 1 << 3;
/// Secure unprivileged access, with SP.
pub const BUS_SU: u32 = 1 << 2;
/// Non-secure privileged access: core 1 under FORCE_CORE_NS.
pub const BUS_NSP: u32 = 1 << 1;
/// Non-secure unprivileged access, with NSP.
pub const BUS_NSU: u32 = 1;

/// The offset of the bus register of the boot ROM.
pub const ROM: u32 = 0x014;
/// The offset of the bus register of the execute-in-place window of the flash memory.
pub const XIP_MAIN: u32 = 0x018;
/// The offset of the bus register of SRAM0; SRAMn is at `SRAM0 + 4 * n`.
pub const SRAM0: u32 = 0x01c;
/// The offset of the bus register of TIMER1.
pub const TIMER1: u32 = 0x09c;
/// The offset of the bus register of the self-hosted debug window.
pub const CORESIGHT_PERIPH: u32 = 0x05c;

/// The SRAM banks of core 0: SRAM0 to SRAM3, at 0x20000000 to 0x2003FFFF (SPH-CHIP-RP2350-012).
pub const CORE0_BANKS: [u32; 4] = [0, 1, 2, 3];
/// The SRAM banks of core 1: SRAM4 to SRAM7, at 0x20040000 to 0x2007FFFF.
pub const CORE1_BANKS: [u32; 4] = [4, 5, 6, 7];
/// The SRAM bank that both cores use: SRAM8, at 0x20080000 to 0x20080FFF.
pub const SHARED_BANK: u32 = 8;
/// The bank that no task uses: SRAM9.
pub const FREE_BANK: u32 = 9;

/// Gives the offset of the bus register of SRAM bank `bank`.
pub const fn sram(bank: u32) -> u32 {
    SRAM0.saturating_add(bank.saturating_mul(4))
}

/// The access of core 0 alone, Secure, privileged and unprivileged, with the debugger: what core 0
/// keeps of a block that core 1 may not reach.
const CORE0_ONLY: u32 = BUS_DBG | BUS_CORE0 | BUS_SP | BUS_SU;
/// The access of a block that both cores reach: core 0 Secure, core 1 Non-secure under
/// FORCE_CORE_NS, privileged and unprivileged, with the debugger. The DMA does not pass.
const BOTH: u32 = CORE0_ONLY | BUS_CORE1 | BUS_NSP | BUS_NSU;
/// The access of a block of core 1 alone, Non-secure, with the debugger.
const CORE1_ONLY: u32 = BUS_DBG | BUS_CORE1 | BUS_NSP | BUS_NSU;

/// Gives the bus register value of a memory register of ACCESSCTRL for a system of two cores: the
/// boot ROM, the flash memory and SRAM8 for both cores, SRAM4 to SRAM7 for core 1 alone, and each
/// other bank for core 0 alone. `None` for an offset that is not a memory register
/// (SPH-CHIP-RP2350-013).
pub const fn memory_access(offset: u32) -> Option<u32> {
    if offset == ROM || offset == XIP_MAIN || offset == sram(SHARED_BANK) {
        return Some(BOTH);
    }
    let mut bank = 0;
    // HA-ALLOW(HA-BOUNDED-LOOP): one pass for each of the ten banks.
    while bank < 10 {
        if offset == sram(bank) {
            if bank >= CORE1_BANKS[0] && bank <= CORE1_BANKS[3] {
                return Some(CORE1_ONLY);
            }
            return Some(CORE0_ONLY);
        }
        bank = bank.saturating_add(1);
    }
    None
}

/// Gives the bus register value of a peripheral register of ACCESSCTRL for a system of two cores,
/// from the value that the bus permission of core 0 gives it (SPH-CHIP-RP2350-005): TIMER1 for both
/// cores, and each other peripheral without core 1 and without Non-secure access
/// (SPH-CHIP-RP2350-013). Core 0 keeps TIMER1, because a reset of core 0 does not reset ACCESSCTRL,
/// and each boot of core 0 writes the count of TIMER0 into TIMER1 before the domain setting.
pub const fn peripheral_access(offset: u32, core0_value: u32) -> u32 {
    if offset == TIMER1 {
        return BOTH;
    }
    core0_value & !(BUS_CORE1 | BUS_NSP | BUS_NSU)
}

/// The offset of the first bus register of ACCESSCTRL, ROM.
pub const FIRST_BUS: u32 = ROM;
/// The offset of the last bus register of ACCESSCTRL, XIP_AUX.
pub const LAST_BUS: u32 = 0x0e8;
/// The offset of ACCESSCTRL_LOCK.
pub const LOCK: u32 = 0x000;
/// ACCESSCTRL_LOCK: core 1 locked. The DMA is locked from reset. Core 0 stays writable, so that
/// core 0 keeps the setting that it made.
pub const LOCK_CORE1: u32 = 1 << 1;
/// ACCESSCTRL_LOCK: core 1 and the DMA locked. The DMA bit reads 1 from reset.
pub const LOCK_CORE1_DMA: u32 = (1 << 2) | (1 << 1);

/// Gives the value of bus register `offset`, from its present value, for a system of two cores: the
/// memory value for a memory register, else the peripheral value (SPH-CHIP-RP2350-013).
pub const fn domain_value(offset: u32, present: u32) -> u32 {
    let Some(value) = memory_access(offset) else {
        return peripheral_access(offset, present & 0xff);
    };
    value
}

/// Gives the word that core 0 writes to bus register `offset` before it starts core 1: the bus
/// permission of core 0 for a peripheral of [`crate::ENDPOINTS`] (SPH-CHIP-RP2350-005), then the domain of
/// core 1, with the password (SPH-CHIP-RP2350-013).
pub fn domain_word(offset: u32, present: u32, regions: &[RegionEntry]) -> u32 {
    let core0 = if let Some(endpoint) = endpoint_at(offset) {
        access_word(endpoint, present, regions)
    } else {
        present
    };
    PASSWORD | domain_value(offset, core0)
}

/// Tells whether the read-back `read` of a register of ACCESSCTRL holds the access bits of the word
/// `written`. The password does not read back (SPH-CHIP-RP2350-013).
pub const fn reads_back(written: u32, read: u32) -> bool {
    written & 0xff == read & 0xff
}

/// Tells whether core 1 under FORCE_CORE_NS passes a bus register of value `value`: its core bit and
/// its Non-secure privileged bit are set.
pub const fn core1_passes(value: u32) -> bool {
    value & BUS_CORE1 != 0 && value & BUS_NSP != 0
}

#[cfg(test)]
mod tests;
