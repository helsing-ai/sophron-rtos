// @relation(SPH-CHIP-U5-011, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The values of the instruction cache (SPH-CHIP-U5-011): an invalidation, the 2-way mode, then the
//! enable (RM0456, sections 8.4 and 8.7). The values are here for the host tests; the register
//! access is in the target build.

/// ICACHE_CR.EN, bit 0.
pub const CR_EN: u32 = 1;
/// ICACHE_CR.CACHEINV, bit 1: invalidates the whole cache; the hardware clears it.
pub const CR_CACHEINV: u32 = 1 << 1;
/// ICACHE_CR.WAYSEL, bit 2: the 2-way set associative mode. Software writes it only while EN is
/// clear.
pub const CR_WAYSEL: u32 = 1 << 2;
/// ICACHE_SR.BUSYF, bit 0: an invalidation runs.
pub const SR_BUSYF: u32 = 1;

/// ICACHE_CR with the cache disabled and the 2-way mode, which the reset handler writes first, so
/// that WAYSEL takes its value. Clearing EN invalidates the cache (RM0456, section 8.4.3).
pub const CR_DISABLED: u32 = CR_WAYSEL;
/// ICACHE_CR that starts the invalidation, with the 2-way mode and the cache disabled.
pub const CR_INVALIDATE: u32 = CR_WAYSEL | CR_CACHEINV;
/// ICACHE_CR with the cache enabled in the 2-way mode, which the reset handler writes after BUSYF
/// clears: a cache that is enabled during an invalidation treats each access as not cacheable
/// (RM0456, section 8.4.4).
pub const CR_ENABLED: u32 = CR_WAYSEL | CR_EN;

#[cfg(test)]
mod tests;
