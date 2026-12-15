// @relation(SPH-PORT-085, SPH-PORT-086, SPH-STK-054, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The start-up test of each RAM that a chip layer declares, in two passes (SPH-PORT-085).
//!
//! The reset code runs on a stack in RAM, so no pass can test the words of its own stack. The first
//! pass tests each word outside a window of [`RESET_STACK_WINDOW`] bytes below the initial stack
//! pointer, while the reset code runs in that window. The reset code then continues on a stack below
//! the window, in RAM that the first pass tested, and the second pass tests the window. No frame of
//! the reset code lives across a change of the stack, so the test destroys no value that the code
//! uses. The decisions are here, so that a host test reaches them; a chip layer gives the access of
//! one word of its RAM.

use crate::march::{MarchFailure, MarchMemory, march_c_minus};
use crate::target::Processor;

/// The bytes below the initial stack pointer that the reset code uses while the first pass runs.
/// The first pass does not test them; the second pass does.
pub const RESET_STACK_WINDOW: u32 = 1024;

/// A RAM that a chip layer declares: its lowest address and its size in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ram {
    /// The lowest address.
    pub base: u32,
    /// The size in bytes.
    pub size: u32,
}

/// The access of the words of a RAM by address, at the width that the RAM needs.
pub trait RamAccess {
    /// The width of each access in bytes: 4 or 8.
    const WIDTH: u32;
    /// The value of a word with each bit set.
    const ONES: u64;

    /// Writes the word at `address` with each bit set when `ones` is true, and with zero otherwise.
    fn write(&mut self, address: u32, ones: bool);

    /// Reads the word at `address`.
    fn read(&mut self, address: u32) -> u64;
}

/// The two passes of the start-up test.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RamPass {
    /// Each word of each RAM outside the window below the initial stack pointer.
    OutsideWindow,
    /// Each word of each RAM inside the window.
    Window,
}

/// A failure of the start-up test.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RamFault {
    /// A RAM or the window is not aligned to the access width, or passes the end of the address
    /// space: the declaration of the chip layer is wrong, and no word is tested.
    Plan,
    /// The word at `address` gave a wrong value in element `element` of March C-.
    Word {
        /// The address of the word.
        address: u32,
        /// The element of March C-, 2 to 6.
        element: u8,
    },
}

/// The window of the reset stack: at least the [`RESET_STACK_WINDOW`] bytes below `stack_top`, from
/// an address aligned to 16 bytes, or the bytes from zero when `stack_top` is lower. The second
/// pass runs on a stack whose top is the base of the window, so the base is aligned for each
/// calling convention.
pub const fn reset_window(stack_top: u32) -> Ram {
    let base = stack_top.saturating_sub(RESET_STACK_WINDOW) & !0xF;
    Ram {
        base,
        size: stack_top.saturating_sub(base),
    }
}

/// The RAM that a chip layer declares, with the access of its words, for the start-up test.
pub trait RamPlan {
    /// Runs pass `pass` of the start-up test over each RAM that the chip layer declares, with the
    /// window `window`, at the access width of each RAM. A chip layer calls [`test_rams`] for each
    /// group of RAMs of one width.
    fn test(pass: RamPass, window: Ram) -> Result<(), RamFault>;
}

/// What the reset code does after the start-up RAM test.
pub trait AfterRamTest {
    /// Continues the reset after both passes: the copy of the kernel data, and the rest of the reset
    /// handler. It runs on a stack below the window, and does not return.
    fn tested() -> !;

    /// Commands the safe state after a failed pass (SPH-PORT-085). It does not return.
    fn failed() -> !;
}

/// Runs the start-up RAM test of the chip layer `R` from the reset code, whose stack starts at
/// `stack_top` (SPH-PORT-085). The first pass runs on the stack of the caller. The processor `P` then
/// continues on a stack below the window, where the second pass runs, and then [`AfterRamTest::tested`].
/// A failed pass gives [`AfterRamTest::failed`]. No frame of the caller is used after the change of
/// the stack, so the second pass can destroy it.
pub fn start_up_ram_test<P: Processor, R: RamPlan, K: AfterRamTest>(stack_top: u32) -> ! {
    let window = reset_window(stack_top);
    let Ok(()) = R::test(RamPass::OutsideWindow, window) else {
        K::failed()
    };
    P::continue_on_stack(window.base, second_pass::<R, K>, stack_top)
}

/// The entry of the second pass on the stack below the window: the calling convention of the
/// processor operation, and nothing else.
extern "C" fn second_pass<R: RamPlan, K: AfterRamTest>(stack_top: u32) -> ! {
    finish_ram_test::<R, K>(stack_top)
}

/// The second pass of the start-up RAM test, on a stack below the window of `stack_top`, then the
/// rest of the reset, or the safe state when the pass fails.
fn finish_ram_test<R: RamPlan, K: AfterRamTest>(stack_top: u32) -> ! {
    let Ok(()) = R::test(RamPass::Window, reset_window(stack_top)) else {
        K::failed()
    };
    K::tested()
}

/// Runs pass `pass` of the start-up test over each RAM of `rams`, with the window `window`. Gives
/// the first failure; on `Ok`, each word that the pass tested holds zero (SPH-PORT-086).
pub fn test_rams<A: RamAccess>(
    rams: &[Ram],
    window: Ram,
    pass: RamPass,
    access: &mut A,
) -> Result<(), RamFault> {
    let Some(window_end) = end_of(window) else {
        return Err(RamFault::Plan);
    };
    if !aligned::<A>(window) {
        return Err(RamFault::Plan);
    }
    for ram in rams {
        let Some(ram_end) = end_of(*ram) else {
            return Err(RamFault::Plan);
        };
        if !aligned::<A>(*ram) {
            return Err(RamFault::Plan);
        }
        let parts = parts_of(ram.base, ram_end, window.base, window_end, pass);
        for (start, end) in parts {
            let result = test_part(access, start, end);
            let Ok(()) = result else {
                return result;
            };
        }
    }
    Ok(())
}

/// Gives the address after the last byte of `ram`, or `None` when it passes the address space.
const fn end_of(ram: Ram) -> Option<u32> {
    ram.base.checked_add(ram.size)
}

/// Tells whether the base and the size of `ram` are multiples of the access width.
fn aligned<A: RamAccess>(ram: Ram) -> bool {
    let base_aligned = ram.base.checked_rem(A::WIDTH) == Some(0);
    let size_aligned = ram.size.checked_rem(A::WIDTH) == Some(0);
    base_aligned && size_aligned
}

/// Gives the parts of the RAM `[start, end)` that pass `pass` tests, as address ranges; an empty
/// part has its start at its end. The first pass tests the part below the window and the part above
/// it, and the second pass the part inside it.
const fn parts_of(
    start: u32,
    end: u32,
    window_start: u32,
    window_end: u32,
    pass: RamPass,
) -> [(u32, u32); 2] {
    let low = max(start, window_start);
    let high = min(end, window_end);
    if let RamPass::Window = pass {
        return [(low, max(low, high)), (end, end)];
    }
    let below_end = min(end, window_start);
    let above_start = max(start, window_end);
    [
        (start, max(start, below_end)),
        (above_start, max(above_start, end)),
    ]
}

const fn max(a: u32, b: u32) -> u32 {
    if a > b { a } else { b }
}

const fn min(a: u32, b: u32) -> u32 {
    if a < b { a } else { b }
}

/// Runs March C- over the words of `[start, end)`. It is one function in the executable for each
/// part, so that the start-up test adds little code to each kernel image.
#[inline(never)]
fn test_part<A: RamAccess>(access: &mut A, start: u32, end: u32) -> Result<(), RamFault> {
    let words = end.saturating_sub(start).checked_div(A::WIDTH).unwrap_or(0);
    let mut part = Part { access, start };
    let Err(MarchFailure { element, word }) = march_c_minus(&mut part, words) else {
        return Ok(());
    };
    Err(RamFault::Word {
        address: address_of::<A>(start, word),
        element,
    })
}

/// Gives the address of word `index` of a part that starts at `start`.
fn address_of<A: RamAccess>(start: u32, index: u32) -> u32 {
    start.saturating_add(index.saturating_mul(A::WIDTH))
}

/// One part of a RAM, as the March C- routine sees it: words by index.
struct Part<'access, A: RamAccess> {
    access: &'access mut A,
    start: u32,
}

impl<A: RamAccess> MarchMemory for Part<'_, A> {
    const ONES: u64 = A::ONES;

    fn write(&mut self, index: u32, ones: bool) {
        self.access.write(address_of::<A>(self.start, index), ones);
    }

    fn read(&mut self, index: u32) -> u64 {
        self.access.read(address_of::<A>(self.start, index))
    }
}

#[cfg(kani)]
mod proofs;
#[cfg(test)]
mod tests;
