// @relation(SPH-PORT-096, SPH-PORT-098, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The register type: an address that the compiler checks (SPH-PORT-096), and the access through
//! the functions of [`crate::access`] (SPH-PORT-098).

use crate::access::{load_u32, store_u8, store_u16, store_u32};
use core::marker::PhantomData;
use core::mem::{align_of, size_of};
use core::ops::Range;

/// The address areas of a chip that hold its registers.
///
/// # Safety
///
/// Each area shall be mapped for a volatile access of each width that a register in it uses, and
/// shall hold no memory of a Rust allocation: no static, no stack and no memory of a task. A
/// volatile access outside each Rust allocation is then sound, and the access does not change a
/// value that Rust code holds.
// SAFETY: the trait is unsafe so that each chip layer states its register areas in an `unsafe impl`,
// which a reviewer checks against the memory map of the chip (SPH-PORT-098).
#[allow(unsafe_code)]
pub unsafe trait RegisterAreas {
    /// Each area, as its first address and the address after its end.
    const AREAS: &'static [Range<usize>];
}

mod sealed {
    /// Only this crate implements [`super::Width`].
    pub trait Sealed {}
    impl Sealed for u8 {}
    impl Sealed for u16 {}
    impl Sealed for u32 {}
}

/// An access width of a register: `u8`, `u16` or `u32`.
pub trait Width: sealed::Sealed + Copy {
    /// Writes `value` at `address`, which a [`Register`] of this width holds.
    fn store(address: usize, value: Self);
}

impl Width for u8 {
    #[inline]
    fn store(address: usize, value: u8) {
        store_u8(address, value);
    }
}

impl Width for u16 {
    #[inline]
    fn store(address: usize, value: u16) {
        store_u16(address, value);
    }
}

impl Width for u32 {
    #[inline]
    fn store(address: usize, value: u32) {
        store_u32(address, value);
    }
}

/// A register of width `W` at an address that the compiler checked (SPH-PORT-096).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Register<W: Width> {
    address: usize,
    width: PhantomData<W>,
}

impl<W: Width> Register<W> {
    /// Gives the register at `BASE + OFFSET`. The compiler refuses an address that overflows, that is
    /// not aligned to `W`, or whose bytes are not inside one area of `A` (SPH-PORT-096). The address
    /// is a constant of the build, also when a constant function of the chip layer forwards `BASE`.
    ///
    /// ```
    /// use core::ops::Range;
    /// use hs_sophron_register::{Register, RegisterAreas};
    ///
    /// struct Chip;
    /// // SAFETY: an example; no code accesses the register.
    /// unsafe impl RegisterAreas for Chip {
    ///     const AREAS: &'static [Range<usize>] = &[0x4000_0000..0x4000_1000];
    /// }
    /// const CONTROL: Register<u32> = Register::new::<Chip, 0x4000_0000, 0x10>();
    /// ```
    ///
    /// An address that is not aligned to the width of the register stops the build:
    ///
    /// ```compile_fail,E0080
    /// # use core::ops::Range;
    /// # use hs_sophron_register::{Register, RegisterAreas};
    /// # struct Chip;
    /// # // SAFETY: an example; no code accesses the register.
    /// # unsafe impl RegisterAreas for Chip {
    /// #     const AREAS: &'static [Range<usize>] = &[0x4000_0000..0x4000_1000];
    /// # }
    /// const CONTROL: Register<u32> = Register::new::<Chip, 0x4000_0000, 0x12>();
    /// ```
    ///
    /// An address outside each area stops the build, also when only its last byte is outside:
    ///
    /// ```compile_fail,E0080
    /// # use core::ops::Range;
    /// # use hs_sophron_register::{Register, RegisterAreas};
    /// # struct Chip;
    /// # // SAFETY: an example; no code accesses the register.
    /// # unsafe impl RegisterAreas for Chip {
    /// #     const AREAS: &'static [Range<usize>] = &[0x4000_0000..0x4000_1000];
    /// # }
    /// const CONTROL: Register<u32> = Register::new::<Chip, 0x4000_0FFC, 0x2>();
    /// ```
    ///
    /// An address that overflows stops the build:
    ///
    /// ```compile_fail,E0080
    /// # use core::ops::Range;
    /// # use hs_sophron_register::{Register, RegisterAreas};
    /// # struct Chip;
    /// # // SAFETY: an example; no code accesses the register.
    /// # unsafe impl RegisterAreas for Chip {
    /// #     const AREAS: &'static [Range<usize>] = &[0x4000_0000..0x4000_1000];
    /// # }
    /// const CONTROL: Register<u8> = Register::new::<Chip, { usize::MAX }, 0x1>();
    /// ```
    #[allow(clippy::panic, reason = "a panic in a constant stops the build")]
    pub const fn new<A: RegisterAreas, const BASE: usize, const OFFSET: usize>() -> Register<W> {
        let address = const {
            let Some(address) = BASE.checked_add(OFFSET) else {
                panic!("the register address overflows");
            };
            if !address.is_multiple_of(align_of::<W>()) {
                panic!("the register address is not aligned to the width of the register");
            }
            if !is_inside(A::AREAS, address, size_of::<W>()) {
                panic!("the register address is outside each register area of the chip");
            }
            address
        };
        Register {
            address,
            width: PhantomData,
        }
    }

    /// Gives the address of the register, for a test or a report. No access goes through it.
    pub const fn address(self) -> usize {
        self.address
    }

    /// Writes `value` to the register.
    #[inline]
    pub fn write(self, value: W) {
        W::store(self.address, value);
    }
}

impl Register<u32> {
    /// Reads the register.
    #[inline]
    pub fn read(self) -> u32 {
        load_u32(self.address)
    }

    /// Reads the register, clears the bits of `clear`, sets the bits of `set`, and writes the
    /// result.
    #[inline]
    pub fn modify(self, clear: u32, set: u32) {
        self.write((self.read() & !clear) | set);
    }
}

/// `COUNT` registers of width `W`, the first at `BASE + OFFSET` and each next one `STRIDE` bytes
/// further, for example one register of each GPIO port of a chip. The compiler checks the first and
/// the last register as [`Register::new`] does, so each register between is also aligned and inside
/// the area (SPH-PORT-096). An index of `COUNT` or more gives no register.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegisterArray<W: Width> {
    first: usize,
    stride: usize,
    count: usize,
    width: PhantomData<W>,
}

impl<W: Width> RegisterArray<W> {
    /// Gives the array. The compiler refuses an array with no register, a stride that is not a
    /// multiple of the width, or a first or a last register that [`Register::new`] refuses, and an
    /// array whose registers are in more than one area (SPH-PORT-096).
    ///
    /// ```
    /// use core::ops::Range;
    /// use hs_sophron_register::{RegisterArray, RegisterAreas};
    ///
    /// struct Chip;
    /// // SAFETY: an example; no code accesses the registers.
    /// unsafe impl RegisterAreas for Chip {
    ///     const AREAS: &'static [Range<usize>] = &[0x5802_0000..0x5802_2C00];
    /// }
    /// const MODER: RegisterArray<u32> = RegisterArray::new::<Chip, 0x5802_0000, 0x00, 0x400, 11>();
    /// assert!(MODER.get(10).is_some());
    /// assert!(MODER.get(11).is_none());
    /// ```
    ///
    /// A last register outside each area stops the build:
    ///
    /// ```compile_fail,E0080
    /// # use core::ops::Range;
    /// # use hs_sophron_register::{RegisterArray, RegisterAreas};
    /// # struct Chip;
    /// # // SAFETY: an example; no code accesses the registers.
    /// # unsafe impl RegisterAreas for Chip {
    /// #     const AREAS: &'static [Range<usize>] = &[0x5802_0000..0x5802_2C00];
    /// # }
    /// const MODER: RegisterArray<u32> = RegisterArray::new::<Chip, 0x5802_0000, 0x00, 0x400, 12>();
    /// ```
    #[allow(clippy::panic, reason = "a panic in a constant stops the build")]
    pub const fn new<
        A: RegisterAreas,
        const BASE: usize,
        const OFFSET: usize,
        const STRIDE: usize,
        const COUNT: usize,
    >() -> RegisterArray<W> {
        let first = const {
            let Some(first) = BASE.checked_add(OFFSET) else {
                panic!("the register address overflows");
            };
            let Some(steps) = COUNT.checked_sub(1) else {
                panic!("a register array holds at least one register");
            };
            if !STRIDE.is_multiple_of(align_of::<W>()) {
                panic!("the stride of a register array is not a multiple of the width");
            }
            let Some(span) = steps.checked_mul(STRIDE) else {
                panic!("the register address overflows");
            };
            let Some(last) = first.checked_add(span) else {
                panic!("the register address overflows");
            };
            if !first.is_multiple_of(align_of::<W>()) {
                panic!("the register address is not aligned to the width of the register");
            }
            let Some(end) = last.checked_add(size_of::<W>()) else {
                panic!("the register address overflows");
            };
            if !is_inside(A::AREAS, first, end.saturating_sub(first)) {
                panic!("a register of the array is outside each register area of the chip");
            }
            first
        };
        RegisterArray {
            first,
            stride: STRIDE,
            count: COUNT,
            width: PhantomData,
        }
    }

    /// Gives the register at `index`, or `None` for an index of the count or more.
    #[inline]
    pub const fn get(self, index: usize) -> Option<Register<W>> {
        if index >= self.count {
            return None;
        }
        // The index is below the count, so the address is at most the last register, which
        // `new` checked: neither the product nor the sum overflows.
        let Some(span) = index.checked_mul(self.stride) else {
            return None;
        };
        let Some(address) = self.first.checked_add(span) else {
            return None;
        };
        Some(Register {
            address,
            width: PhantomData,
        })
    }
}

/// Tells whether the `size` bytes from `address` are inside one area of `areas`.
const fn is_inside(areas: &[Range<usize>], address: usize, size: usize) -> bool {
    let Some(end) = address.checked_add(size) else {
        return false;
    };
    let mut rest = areas;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one area of `areas`.
    while let Some((area, tail)) = rest.split_first() {
        let starts_inside = area.start <= address;
        let ends_inside = end <= area.end;
        if starts_inside && ends_inside {
            return true;
        }
        rest = tail;
    }
    false
}

#[cfg(test)]
mod tests;
