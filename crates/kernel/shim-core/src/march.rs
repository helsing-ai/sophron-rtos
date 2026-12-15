// @relation(SPH-PORT-085, SPH-PORT-086, SPH-STK-054, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The March C- test of a RAM (SPH-PORT-085). The routine is pure: a chip layer gives the access of
//! one word of its RAM through [`MarchMemory`], at the width that its RAM needs.
//!
//! The elements, with ⇑ for an ascending address order and ⇓ for a descending one:
//!
//! 1. ⇑ (w0)
//! 2. ⇑ (r0, w1)
//! 3. ⇑ (r1, w0)
//! 4. ⇓ (r0, w1)
//! 5. ⇓ (r1, w0)
//! 6. ⇑ (r0)
//!
//! This is March C- of van de Goor: ten accesses for each word. It detects each stuck-at fault, each
//! transition fault, each address decoder fault and each unlinked coupling fault between two words.
//! A word is all zeros or all ones in each write, so a coupling between two bits of one word is not
//! in this fault model. The last write to each word writes zero, so a RAM that passes holds zero in
//! each word (SPH-PORT-086).

/// The access of one RAM under test: words of one width, by index from the lowest address.
pub trait MarchMemory {
    /// The value of a word with each bit set: `u32::MAX` for 32-bit words, `u64::MAX` for 64-bit
    /// words.
    const ONES: u64;

    /// Writes word `index` with each bit set when `ones` is true, and with zero otherwise.
    fn write(&mut self, index: u32, ones: bool);

    /// Reads word `index`.
    fn read(&mut self, index: u32) -> u64;
}

/// The element and the word of the first read that did not give the expected value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MarchFailure {
    /// The element of the test, 2 to 6 in the order of the module documentation. Element 1 only
    /// writes.
    pub element: u8,
    /// The index of the word.
    pub word: u32,
}

/// The order of the addresses of one element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Order {
    Ascending,
    Descending,
}

/// The read-and-write elements 2 to 5: the element number, the address order, and the value that
/// each word holds before the element. Each element writes the inverse of that value.
const ELEMENTS: [(u8, Order, bool); 4] = [
    (2, Order::Ascending, false),
    (3, Order::Ascending, true),
    (4, Order::Descending, false),
    (5, Order::Descending, true),
];

/// Runs March C- over the `words` words of `memory`. Gives the first read that failed, or `Ok`
/// when each read gave the expected value; each word then holds zero (SPH-PORT-085, SPH-PORT-086).
/// The test stops at the first failure, because the caller commands the safe state on it.
pub fn march_c_minus<M: MarchMemory>(memory: &mut M, words: u32) -> Result<(), MarchFailure> {
    for index in 0..words {
        memory.write(index, false);
    }
    for (element, order, ones) in ELEMENTS {
        let result = read_and_invert(memory, words, element, order, ones);
        let Ok(()) = result else {
            return result;
        };
    }
    for index in 0..words {
        if memory.read(index) != 0 {
            return Err(MarchFailure {
                element: 6,
                word: index,
            });
        }
    }
    Ok(())
}

/// The expected value of a word: each bit set when `ones` is true, and zero otherwise.
fn pattern<M: MarchMemory>(ones: bool) -> u64 {
    if ones {
        return M::ONES;
    }
    0
}

/// Gives word `step` of `words` in the address order `order`.
fn word_at(order: Order, words: u32, step: u32) -> u32 {
    if order == Order::Ascending {
        return step;
    }
    words.saturating_sub(step).saturating_sub(1)
}

/// One read-and-write element: for each word in the order, read `ones`, then write its inverse. It
/// is one function in the executable for the four elements, so that the start-up test adds little
/// code to each kernel image.
#[inline(never)]
fn read_and_invert<M: MarchMemory>(
    memory: &mut M,
    words: u32,
    element: u8,
    order: Order,
    ones: bool,
) -> Result<(), MarchFailure> {
    for step in 0..words {
        let index = word_at(order, words, step);
        if memory.read(index) != pattern::<M>(ones) {
            return Err(MarchFailure {
                element,
                word: index,
            });
        }
        memory.write(index, !ones);
    }
    Ok(())
}

#[cfg(kani)]
mod proofs;
#[cfg(test)]
mod tests;
