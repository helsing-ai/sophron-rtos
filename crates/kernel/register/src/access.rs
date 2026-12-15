// @relation(SPH-PORT-097, SPH-PORT-098, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The volatile load and store of each access width (SPH-PORT-098). Each function is not generic and
//! not inlined, so that the compiler builds it in this crate, without the pointer check of a debug
//! build (SPH-PORT-097). The methods of `Register` that call them are inlined into the chip layer,
//! so each access is one call.

/// Reads the word at `address`.
#[inline(never)]
pub(crate) fn load_u32(address: usize) -> u32 {
    // SAFETY: `address` comes from a `Register<u32>`: the compiler checked that it is aligned and
    // inside an area that the chip layer declares to hold registers only (SPH-PORT-096). No Rust
    // reference points at a register.
    unsafe { core::ptr::with_exposed_provenance::<u32>(address).read_volatile() }
}

/// Writes the word at `address`.
#[inline(never)]
pub(crate) fn store_u32(address: usize, value: u32) {
    // SAFETY: as for `load_u32`.
    unsafe { core::ptr::with_exposed_provenance_mut::<u32>(address).write_volatile(value) }
}

/// Writes the half-word at `address`.
#[inline(never)]
pub(crate) fn store_u16(address: usize, value: u16) {
    // SAFETY: as for `load_u32`, for a `Register<u16>`.
    unsafe { core::ptr::with_exposed_provenance_mut::<u16>(address).write_volatile(value) }
}

/// Writes the byte at `address`.
#[inline(never)]
pub(crate) fn store_u8(address: usize, value: u8) {
    // SAFETY: as for `load_u32`, for a `Register<u8>`.
    unsafe { core::ptr::with_exposed_provenance_mut::<u8>(address).write_volatile(value) }
}
