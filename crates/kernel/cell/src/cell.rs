// @relation(SPH-CELL-001, SPH-CELL-010, SPH-CELL-011, SPH-CELL-012, SPH-STK-032, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The latest-value cell: a sequence lock over `N` atomic words.

use crate::seq::{Attempt, begin_sequence, classify, next_sequence};
use core::marker::PhantomData;
use core::sync::atomic::{AtomicU32, Ordering, fence};
use hs_sophron_port::Plain;

/// The number of read attempts before a read gives no value (SPH-CELL-010).
pub const MAX_READ_ATTEMPTS: usize = 4;

/// A latest-value cell for a plain type of `N` words.
///
/// The sequence is even when no publish is in progress, and odd during a publish. It stays odd
/// after a publish that a stopped writer did not complete, until the restarted writer completes
/// a publish (SPH-CELL-012). The publish count is half the sequence. A sequence of zero means no
/// publish has completed.
///
/// The layout is C, because separately compiled task images share one cell (SPH-BLD-010).
#[repr(C)]
pub struct Cell<T: Plain<N>, const N: usize> {
    sequence: AtomicU32,
    words: [AtomicU32; N],
    value_type: PhantomData<T>,
}

impl<T: Plain<N>, const N: usize> Cell<T, N> {
    /// Creates a cell with zero storage and no publish.
    pub const fn new() -> Self {
        Cell {
            sequence: AtomicU32::new(0),
            words: [const { AtomicU32::new(0) }; N],
            value_type: PhantomData,
        }
    }

    /// Gives a writer handle. Only the start code of the writer task calls this (SPH-CELL-004).
    pub fn writer(&self) -> CellWriter<'_, T, N> {
        CellWriter { cell: self }
    }

    /// Gives a reader handle. A cell has any number of readers.
    pub fn reader(&self) -> CellReader<'_, T, N> {
        CellReader { cell: self }
    }
}

/// The one writer of a cell.
pub struct CellWriter<'cell, T: Plain<N>, const N: usize> {
    cell: &'cell Cell<T, N>,
}

impl<T: Plain<N>, const N: usize> CellWriter<'_, T, N> {
    /// Publishes a value. The number of steps depends only on `N` (SPH-CELL-011). The first
    /// sequence store is odd also when an earlier run of the writer stopped during a publish
    /// (SPH-CELL-012).
    pub fn publish(&mut self, value: &T) {
        let start = self.cell.sequence.load(Ordering::Relaxed);
        self.cell
            .sequence
            .store(begin_sequence(start), Ordering::Relaxed);
        fence(Ordering::Release);
        let words = value.to_words();
        for (slot, word) in self.cell.words.iter().zip(words.iter()) {
            slot.store(*word, Ordering::Relaxed);
        }
        self.cell
            .sequence
            .store(next_sequence(start), Ordering::Release);
    }
}

/// A reader of a cell.
#[derive(Clone, Copy)]
pub struct CellReader<'cell, T: Plain<N>, const N: usize> {
    cell: &'cell Cell<T, N>,
}

impl<T: Plain<N>, const N: usize> CellReader<'_, T, N> {
    /// Reads the latest complete value and its publish count (SPH-CELL-010).
    ///
    /// Gives `None` when no publish has completed, or when each of [`MAX_READ_ATTEMPTS`] attempts
    /// overlapped a publish.
    pub fn read(&self) -> Option<(T, u32)> {
        for _ in 0..MAX_READ_ATTEMPTS {
            let (attempt, words) = self.attempt();
            if let Attempt::Value(count) = attempt {
                return Some((T::from_words(&words), count));
            }
            if let Attempt::Never = attempt {
                return None;
            }
        }
        None
    }

    /// Reads the sequence, the words and the sequence again, in straight-line code.
    fn attempt(&self) -> (Attempt, [u32; N]) {
        let before = self.cell.sequence.load(Ordering::Acquire);
        let mut words = [0u32; N];
        for (word, slot) in words.iter_mut().zip(self.cell.words.iter()) {
            *word = slot.load(Ordering::Relaxed);
        }
        fence(Ordering::Acquire);
        let after = self.cell.sequence.load(Ordering::Relaxed);
        (classify(before, after), words)
    }
}

#[cfg(test)]
mod tests;
